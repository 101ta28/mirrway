#include "wire.hpp"
#include "audio_session.hpp"
#include <gst/app/gstappsink.h>
#include <atomic>
#include <thread>
#include <cstring>

static std::atomic<bool> approved{false};
static std::atomic<int> gain{0};

extern "C" void mw_prompt(const char* pin) {
    if (!pin || std::strlen(pin)!=4 || std::strspn(pin,"0123456789")!=4 || approved.load()) _exit(6);
    wire::send(2,static_cast<unsigned>(std::atoi(pin)));
}
extern "C" void mw_authenticated() {
    if(!approved.exchange(true)) wire::send(8);
}
extern "C" int mw_allowed() {return approved.load();}
extern "C" void mw_end() {
    if (approved.exchange(false)) { wire::send(7); _exit(0); }
}
extern "C" int mw_volume() {return gain.load();}
extern "C" void mw_ready(void (*stop)()) {
    wire::send(1);
    std::thread([stop] {
        MixerName mixer;
        for(;;) {
            int c=wire::command();
            if(c>100) {approved=false; stop(); return;}
            gain=c;
            mixer.apply();
        }
    }).detach();
}
static GstFlowReturn frame(GstAppSink* sink, gpointer) {
    GstSample* sample=gst_app_sink_pull_sample(sink);
    if (!sample) return GST_FLOW_EOS;
    auto* caps=gst_sample_get_caps(sample);
    auto* buf=gst_sample_get_buffer(sample);
    GstMapInfo map{};
    int w=0,h=0;
    if (approved && caps && buf && gst_structure_get_int(gst_caps_get_structure(caps,0),"width",&w)
        && gst_structure_get_int(gst_caps_get_structure(caps,0),"height",&h)
        && w>0 && h>0 && w<=4096 && h<=4096 && w*h<=4096*2160
        && gst_buffer_map(buf,&map,GST_MAP_READ)) {
        if (map.size==size_t(w)*h*4) wire::send(3,w,h,map.data);
        gst_buffer_unmap(buf,&map);
    }
    gst_sample_unref(sample);
    return GST_FLOW_OK;
}
extern "C" void mw_sink(GstElement* pipeline) {
    auto* sink = gst_bin_get_by_name(GST_BIN(pipeline),"appsink_h264");
    if (!sink) _exit(8);
    auto* caps=gst_caps_from_string("video/x-raw,format=BGRA");
    gst_app_sink_set_caps(GST_APP_SINK(sink),caps);
    gst_caps_unref(caps);
    GstAppSinkCallbacks callbacks{};
    callbacks.new_sample=frame;
    gst_app_sink_set_callbacks(GST_APP_SINK(sink),&callbacks,nullptr,nullptr);
    gst_object_unref(sink);
}

// Run the same decoder, appsink and pipe used for live video without touching the network.
static bool test_video(int width,int height) {
    char spec[512];
    std::snprintf(spec,sizeof spec,
        "videotestsrc num-buffers=6 pattern=ball ! video/x-raw,format=I420,width=%d,height=%d,framerate=25/1 ! "
        "openh264enc ! h264parse ! avdec_h264 ! videoconvert ! videoscale ! appsink name=appsink_h264 sync=true",
        width,height);
    GError* error=nullptr;
    auto* pipeline=gst_parse_launch(spec,&error);
    if (!pipeline || error) return false;
    mw_sink(pipeline);
    auto* bus=gst_element_get_bus(pipeline);
    gst_element_set_state(pipeline,GST_STATE_PLAYING);
    auto* msg=gst_bus_timed_pop_filtered(bus,5*GST_SECOND,static_cast<GstMessageType>(GST_MESSAGE_EOS|GST_MESSAGE_ERROR));
    bool ok=msg && GST_MESSAGE_TYPE(msg)==GST_MESSAGE_EOS;
    if(msg) gst_message_unref(msg);
    gst_element_set_state(pipeline,GST_STATE_NULL);
    gst_object_unref(bus);
    gst_object_unref(pipeline);
    return ok;
}
static int fixture() {
    gst_init(nullptr,nullptr);
    wire::send(1); mw_prompt("1234"); mw_authenticated();
    if(!test_video(320,180) || !test_video(180,320)) return 4;
    while(wire::command()!=255) {}
    return 0;
}

int receiver_main(int,char**);
int main(int argc,char** argv) {
    if (argc==2 && !std::strcmp(argv[1],"--check-mixer")) return MixerName().check() ? 0 : 1;
    wire::init();
    if (argc==2 && !std::strcmp(argv[1],"--fixture")) return fixture();
    if (argc!=3 || std::strcmp(argv[1],"--airplay") || wire::command()!=101) return 2;
    // User input occupies only the value of -n. No arbitrary UxPlay flags or rc file.
    if (!argv[2][0] || argv[2][0]=='-' || std::strlen(argv[2])>48) return 2;
    char* args[] = {argv[0], (char*)"-n",argv[2],(char*)"-nh",(char*)"-pw",
        (char*)"-avdec",(char*)"-vs",(char*)"appsink",(char*)"-as",(char*)"wasapisink",nullptr};
    return receiver_main(10,args);
}
