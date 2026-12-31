#include "wire.hpp"
#include "audio_session.hpp"
#include <gst/app/gstappsink.h>
#include <gst/video/video.h>
#include <atomic>
#include <thread>
#include <cstring>

static std::atomic<bool> approved{false};
static std::atomic<ULONGLONG> first_prompt{0};
static std::atomic<int> audio_state{-1};
static std::atomic<int> gain{0};

extern "C" void mw_prompt(const char* pin) {
    if (!pin || std::strlen(pin)!=4 || std::strspn(pin,"0123456789")!=4 || approved.load()) _exit(6);
    ULONGLONG unset=0;
    first_prompt.compare_exchange_strong(unset,GetTickCount64());
    wire::send(2,static_cast<unsigned>(std::atoi(pin)));
}
extern "C" void mw_authenticated() {
    if (approved.load()) return;
    const auto start=first_prompt.load();
    if (!start || GetTickCount64()-start>=30000) {
        wire::send(6,12);
        _exit(6);
    }
    // Notify the parent before allowing either renderer to publish media.
    wire::send(8);
    approved=true;
    // Audio initialization may have failed before the parent could accept events.
    if (audio_state.load()==0) wire::send(9,0);
}
extern "C" int mw_allowed() {return approved.load();}
extern "C" int mw_audio_failed() {return audio_state.load()==0;}
extern "C" void mw_audio(int ok) {
    // Never let a late successful enqueue mask an audio sink failure.
    int unseen=-1;
    if (ok ? audio_state.compare_exchange_strong(unseen,1) : audio_state.exchange(0)!=0) {
        if (approved) wire::send(9,ok);
    }
}
extern "C" void mw_video_error() { wire::send(6,8); }
extern "C" void mw_discovery_error() { wire::send(6,7); }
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
    GstVideoInfo info{};
    GstVideoFrame mapped{};
    if (approved) {
        if (!caps || !buf || !gst_video_info_from_caps(&info,caps)
            || GST_VIDEO_INFO_FORMAT(&info)!=GST_VIDEO_FORMAT_BGRA
            || info.width<=0 || info.height<=0 || info.width>4096 || info.height>4096
            || info.width*info.height>4096*2160
            || !gst_video_frame_map(&mapped,&info,buf,GST_MAP_READ)) {
            gst_sample_unref(sample);
            mw_video_error();
            return GST_FLOW_ERROR;
        }
        const auto* data=static_cast<const uint8_t*>(GST_VIDEO_FRAME_PLANE_DATA(&mapped,0));
        const int stride=GST_VIDEO_FRAME_PLANE_STRIDE(&mapped,0);
        const int bytes=info.width*4;
        if (stride==bytes) {
            wire::send(3,info.width,info.height,data);
        } else if (stride>=bytes) {
            // A hardware or aligned buffer can have padding at the end of each row.
            std::vector<uint8_t> packed(size_t(bytes)*info.height);
            for (int y=0;y<info.height;++y)
                std::memcpy(packed.data()+size_t(y)*bytes,data+size_t(y)*stride,bytes);
            wire::send(3,info.width,info.height,packed.data());
        } else {
            mw_video_error();
        }
        gst_video_frame_unmap(&mapped);
    }
    gst_sample_unref(sample);
    return GST_FLOW_OK;
}
extern "C" void mw_sink(GstElement* pipeline) {
    auto* sink = gst_bin_get_by_name(GST_BIN(pipeline),"appsink_h264");
    if (!sink) _exit(8);
    gst_app_sink_set_max_buffers(GST_APP_SINK(sink),1);
    auto* caps=gst_caps_from_string("video/x-raw,format=BGRA");
    gst_app_sink_set_caps(GST_APP_SINK(sink),caps);
    gst_caps_unref(caps);
    GstAppSinkCallbacks callbacks{};
    callbacks.new_sample=frame;
    gst_app_sink_set_callbacks(GST_APP_SINK(sink),&callbacks,nullptr,nullptr);
    gst_object_unref(sink);
}

// Run the same decoder, appsink and pipe used for live video without touching the network.
static bool test_video(int width,int height,bool soak=false) {
    char spec[512];
    std::snprintf(spec,sizeof spec,
        "videotestsrc num-buffers=%d pattern=ball ! video/x-raw,format=I420,width=%d,height=%d,framerate=%d/1 ! "
        "openh264enc ! h264parse ! avdec_h264 ! videoconvert ! videoscale ! appsink name=appsink_h264 sync=true",
        soak ? -1 : 6,width,height,soak ? 30 : 25);
    GError* error=nullptr;
    auto* pipeline=gst_parse_launch(spec,&error);
    if (!pipeline || error) return false;
    mw_sink(pipeline);
    auto* bus=gst_element_get_bus(pipeline);
    gst_element_set_state(pipeline,GST_STATE_PLAYING);
    GstMessage* msg=nullptr;
    do {
        msg=gst_bus_timed_pop_filtered(bus,soak ? 100*GST_MSECOND : 5*GST_SECOND,
            static_cast<GstMessageType>(GST_MESSAGE_EOS|GST_MESSAGE_ERROR));
    } while(soak && !msg && !wire::stopped());
    bool ok=soak ? !msg : msg && GST_MESSAGE_TYPE(msg)==GST_MESSAGE_EOS;
    if(msg) gst_message_unref(msg);
    gst_element_set_state(pipeline,GST_STATE_NULL);
    gst_object_unref(bus);
    gst_object_unref(pipeline);
    return ok;
}
static int fixture(bool soak=false) {
    gst_init(nullptr,nullptr);
    wire::send(1); mw_prompt("1234"); mw_authenticated();
    if (soak) return test_video(wire::soak_width,wire::soak_height,true) ? 0 : 4;
    if(!test_video(320,180) || !test_video(180,320)) return 4;
    while(wire::command()!=255) {}
    return 0;
}

int receiver_main(int,char**);
static bool valid_name(const char* name,size_t bytes) {
    if (!bytes || bytes>48 || name[0]=='-' || name[0]==' ' || name[bytes-1]==' ' ||
        !g_utf8_validate(name,bytes,nullptr) || g_utf8_strlen(name,bytes)>32) return false;
    for (auto* p=name; p<name+bytes; p=g_utf8_next_char(p)) {
        const auto c=g_utf8_get_char(p);
        if (!g_unichar_isalnum(c) && c!=' ' && c!='_' && c!='-') return false;
    }
    return true;
}

// Read UTF-8 directly from the private pipe. Passing through the Windows ANSI
// argv conversion corrupts names outside the current system code page.
static bool read_name(char (&name)[49]) {
    const int bytes=wire::command();
    if (bytes<=0 || bytes>48) return false;
    for (int i=0;i<bytes;++i) {
        int c=wire::command();
        if (c==255) return false;
        name[i]=static_cast<char>(c);
    }
    return valid_name(name,bytes);
}

int main(int argc,char** argv) {
    if (argc==2 && !std::strcmp(argv[1],"--check-mixer")) return MixerName().check() ? 0 : 1;
    wire::init();
    if (argc==2 && !std::strcmp(argv[1],"--fixture")) return fixture();
    if (argc==2 && !std::strcmp(argv[1],"--soak")) return fixture(true);
    if (argc==2 && !std::strcmp(argv[1],"--check-audio-error")) {
        mw_audio(0);
        mw_prompt("0037");
        mw_authenticated();
        mw_audio(1);
        return 0;
    }
    if (argc==2 && !std::strcmp(argv[1],"--check-name")) {
        char test[49]{};
        return read_name(test) ? 0 : 2;
    }
    if ((argc!=2 && argc!=3) || std::strcmp(argv[1],"--airplay") || wire::command()!=101) return 2;
    char utf8[49]{};
    if (argc==2 && !read_name(utf8)) return 2;
    char* name=argc==2 ? utf8 : argv[2];
    // User input occupies only the value of -n. No arbitrary UxPlay flags or rc file.
    if (argc==3 && !valid_name(name,std::strlen(name))) return 2;
    char* args[] = {argv[0], (char*)"-n",name,(char*)"-nh",(char*)"-pw",
        (char*)"-avdec",(char*)"-vs",(char*)"appsink",(char*)"-as",(char*)"wasapisink",nullptr};
    return receiver_main(10,args);
}
