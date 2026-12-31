#include "../wire.hpp"
#include "../audio_session.hpp"
#include "Logging.h"
#include "Device/AppleUsbDiscovery.h"
#include "Transport/LibUsb0Transport.h"
#include "iPhoneMirror/CoreApi.h"
#include <thread>
#include <atomic>
#include <string>
using namespace iPhoneMirror;

// Do not initialize Mirract's file logger or persist device metadata.
namespace iPhoneMirror::logging {
void initialize() {}
void shutdown() {}
void write(std::string_view) noexcept {}
void write(Level,std::string_view,std::string_view) noexcept {}
void write_event(Level,std::string_view,std::string_view,std::string_view) noexcept {}
std::string fingerprint(std::string_view) noexcept {return "redacted";}
}

int fail(unsigned reason) { wire::send(6,reason); return 1; }

static int run() {
    DeviceInfo devices[16]{};
    uint32_t count=16;
    if(im_refresh_devices_ex(devices,&count,1)!=0 || count>16) return fail(1);
    std::vector<DeviceInfo> list;
    for (uint32_t i=0;i<count;++i) {
        auto& d=devices[i];
        if(!d.usb_connected || !d.udid[0]) continue;
        unsigned status = !d.pair_record_present ? 0 : !d.lockdown_accessible ? 1 : 2;
        if(status==2 && transport::libusb0_installed()) {
            std::wstring wide(d.udid);
            if(device::inspect_apple_usb_filter_stack(std::string(wide.begin(),wide.end())).safety==device::AppleUsbFilterSafety::Safe)
                status=3;
        }
        wire::send(4,static_cast<uint32_t>(list.size()),status);
        list.push_back(d);
    }
    wire::send(5);
    int index=wire::command()-128;
    if(index<0 || index>=static_cast<int>(list.size())) return 0;
    auto& d=list[index];
    if(!d.pair_record_present || !d.lockdown_accessible) return fail(2);
    std::wstring wide(d.udid);
    if(device::inspect_apple_usb_filter_stack(std::string(wide.begin(),wide.end())).safety!=device::AppleUsbFilterSafety::Safe) return fail(3);
    int32_t found=0;
    if(im_is_libusb0_device_available(d.udid,&found)!=0 || !found) return fail(3);
    CaptureOptions opts{sizeof(CaptureOptions),ApiVersion,1920,1920,60,1,0.f,{}};
    MixerName mixer;
    mixer.apply();
    SessionHandle handle{};
    if(im_session_create(d.udid,&opts,&handle)!=0) return fail(4);
    wire::send(8);
    std::vector<uint8_t> pixels(1920*1920*4);
    int64_t previous=-1;
    int error=0;
    for (;;) {
        DWORD available=0;
        if(!PeekNamedPipe(GetStdHandle(STD_INPUT_HANDLE),nullptr,0,nullptr,&available,nullptr)) break;
        if(available) {
            int v=wire::command();
            if(v>100) break;
            im_session_set_audio_volume(handle,v/100.f);
        }
        CaptureStatus status{};
        status.struct_size=sizeof status;
        if(im_session_get_status(handle,&status)!=0 || status.state==CaptureState::Error || status.state==CaptureState::Stopped) {
            error=4; break;
        }
        int64_t timestamp{};
        if(im_session_get_latest_video_timestamp(handle,&timestamp)==0 && previous!=timestamp) {
            VideoFrameInfo info{};
            info.struct_size=sizeof info;
            uint32_t size=static_cast<uint32_t>(pixels.size());
            if(im_session_copy_latest_video_frame(handle,&info,pixels.data(),&size,1920,1920)==0 &&
               info.width && info.height && info.width<=1920 && info.height<=1920 &&
               info.pixel_format==1 && info.stride==info.width*4 && size==info.stride*info.height) {
                previous=timestamp;
                wire::send(3,info.width,info.height,pixels.data());
            }
        }
        Sleep(8);
    }
    if(im_session_stop(handle)!=0) error=5;
    im_session_destroy(handle);
    return error ? fail(error) : 0;
}

int main(int argc,char** argv) {
    if (argc==2 && std::string(argv[1])=="--check-mixer") return MixerName().check() ? 0 : 1;
    wire::init();
    if(argc==2 && std::string(argv[1])=="--fixture") return wire::fixture(true);
    if(argc!=2 || std::string(argv[1])!="--usb" || wire::command()!=101) return 2;
    SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(im_initialize()!=0) return fail(1);
    int result=run();
    im_shutdown();
    return result;
}
