#include "../wire.hpp"
#include "../audio_session.hpp"
#include "Logging.h"
#include "Device/AppleUsbDiscovery.h"
#include "Transport/LibUsb0Transport.h"
#include "iPhoneMirror/CoreApi.h"
#include <algorithm>
#include <atomic>
#include <string>
using namespace iPhoneMirror;

// Mirract's CaptureStatus counts packets even if WASAPI failed. Its audio
// thread must never wait on the parent's pipe. Only publish state changes
// from the capture loop, after authorization (wire event 9).
enum class Audio : int { Unknown=-1, Failed=0, Received=1, Started=2 };
static std::atomic<Audio> output{Audio::Unknown};
static void report_audio(bool packets, MixerName* mixer=nullptr) {
    static Audio last=Audio::Unknown;
    auto state=output.load();
    if (state==Audio::Unknown && packets) state=Audio::Received;
    if (state==Audio::Unknown || state==last) return;
    wire::send(9,static_cast<unsigned>(state));
    last=state;
    if (state==Audio::Started && mixer) mixer->refresh();
}

// Do not initialize Mirract's file logger or persist device metadata.
namespace iPhoneMirror::logging {
void initialize() {}
void shutdown() {}
void write(std::string_view line) noexcept {
    // These fixed event names are from the pinned Mirract revision. Do not
    // copy payloads, error details or device information into diagnostics.
    if (line.starts_with("wasapi endpoint_error=") ||
        line.starts_with("wasapi initialization_disabled ") ||
        line.starts_with("wasapi CoInitializeEx failed=")) output=Audio::Failed;
    else if (line.starts_with("wasapi playback_started ")) output=Audio::Started;
}
void write(Level,std::string_view,std::string_view) noexcept {}
void write_event(Level,std::string_view,std::string_view,std::string_view) noexcept {}
std::string fingerprint(std::string_view) noexcept {return "redacted";}
}

int fail(unsigned reason) { wire::send(6,reason); return 1; }

// Export just the family and a readiness code. Never send user-assigned names or IDs.
enum Readiness : unsigned {
    NeedsTrust, NeedsUnlock, MissingDriver, Candidate, Blocked, UnknownFilter,
    Unsupported, UnknownDevice
};

static unsigned family(const DeviceInfo& d) {
    std::wstring_view model(d.product_type);
    if (model.starts_with(L"iPhone")) return 1;
    if (model.starts_with(L"iPad")) return 2;
    return 0;
}

static Readiness readiness(const DeviceInfo& d) {
    // Core's filter lookup normalizes a narrow USB serial. Never truncate
    // UTF-16 code units into an unrelated ASCII serial during that check.
    std::string serial;
    for (wchar_t c : d.udid) {
        if (!c) break;
        if (c > 0x7f) return UnknownDevice;
        serial.push_back(static_cast<char>(c));
    }
    if (serial.empty() || serial.size()==MaxUdid) return UnknownDevice;
    if (d.product_type[0] && !family(d)) return Unsupported;
    if (!d.pair_record_present) return NeedsTrust;
    if (!d.lockdown_accessible) return NeedsUnlock;
    if (!family(d)) return UnknownDevice;
    if (!transport::libusb0_installed() || !transport::libusb0_available()) return MissingDriver;
    const auto filter = device::inspect_apple_usb_filter_stack(serial);
    switch (filter.safety) {
        case device::AppleUsbFilterSafety::Safe: return Candidate;
        case device::AppleUsbFilterSafety::Unsafe: return Blocked;
        default: return UnknownFilter;
    }
}

static bool refresh(std::vector<DeviceInfo>& list) {
    DeviceInfo devices[16]{};
    uint32_t count=16;
    list.clear();
    if(im_refresh_devices_ex(devices,&count,1)!=0 || count>16) return false;
    for (uint32_t i=0;i<count;++i) {
        if (!devices[i].usb_connected) continue;
        if (devices[i].udid[MaxUdid-1] || devices[i].product_type[MaxProductType-1]) return false;
        list.push_back(devices[i]);
    }
    return true;
}

static int run() {
    std::vector<DeviceInfo> list;
    std::wstring selected;
    for (;;) {
        if (!refresh(list)) return fail(1);
        for (size_t i=0; i<list.size(); ++i) {
            wire::send(4,static_cast<uint32_t>(i),(family(list[i])<<8) | readiness(list[i]));
        }
        wire::send(5);
        const int command = wire::command();
        if (command==102) continue;
        const int index=command-128;
        if(index<0 || index>=static_cast<int>(list.size())) return 0;
        selected=list[index].udid;
        break;
    }
    // Device order and trust may have changed while the list was visible.
    if (wire::stopped()) return 0;
    if (!refresh(list)) return fail(1);
    auto it=std::find_if(list.begin(),list.end(),[&](const auto& d){ return selected==d.udid; });
    if (selected.empty() || it==list.end()) return fail(14);
    const auto& d=*it;
    const auto state=readiness(d);
    if (state==NeedsTrust || state==NeedsUnlock) return fail(2);
    if (state!=Candidate) return fail(3);
    int32_t found=0;
    if(im_is_libusb0_device_available(d.udid,&found)!=0 || !found) return fail(3);
    CaptureOptions opts{sizeof(CaptureOptions),ApiVersion,1920,1920,60,1,0.f,{}};
    MixerName mixer;
    mixer.apply();
    SessionHandle handle{};
    // Refresh and driver checks may block. Don't start capture after cancellation.
    // The parent sends its current gain again after authorization.
    if (wire::stopped()) return 0;
    switch (static_cast<Result>(im_session_create(d.udid,&opts,&handle))) {
        case Result::Ok: break;
        case Result::DeviceNotFound: return fail(14);
        case Result::SessionAlreadyExists: return fail(15);
        case Result::DriverSafetyBlocked:
        case Result::CaptureBackendUnavailable: return fail(3);
        case Result::UsbConfigurationNotReady: return fail(16);
        default: return fail(4);
    }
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
            if(im_session_set_audio_volume(handle,v/100.f)!=0) output=Audio::Failed;
        }
        CaptureStatus status{};
        status.struct_size=sizeof status;
        if(im_session_get_status(handle,&status)!=0) { error=4; break; }
        if(status.state==CaptureState::Error || status.state==CaptureState::Stopped) {
            switch (status.failure_kind) {
                case CaptureFailureKind::DeviceDisconnected: error=14; break;
                case CaptureFailureKind::ExistingSession: error=15; break;
                case CaptureFailureKind::Driver: error=3; break;
                case CaptureFailureKind::NoVideoFrames: error=13; break;
                case CaptureFailureKind::VideoStream:
                case CaptureFailureKind::InvalidVideoDimensions: error=8; break;
                default: error=4; break;
            }
            break;
        }
        report_audio(status.audio_packets!=0,&mixer);
        int64_t timestamp{};
        if(im_session_get_latest_video_timestamp(handle,&timestamp)==0 && previous!=timestamp) {
            VideoFrameInfo info{};
            info.struct_size=sizeof info;
            uint32_t size=static_cast<uint32_t>(pixels.size());
            if(im_session_copy_latest_video_frame(handle,&info,pixels.data(),&size,1920,1920)==0) {
                if (!info.width || !info.height || info.width>1920 || info.height>1920 ||
                    info.pixel_format!=1 || info.stride!=info.width*4 || size!=info.stride*info.height) {
                    error=8; break;
                }
                if (previous!=info.timestamp_100ns) {
                    previous=info.timestamp_100ns;
                    wire::send(3,info.width,info.height,pixels.data());
                }
            }
        }
        Sleep(8);
    }
    // Clear the preview immediately, even if restoring the normal Apple USB
    // configuration takes several seconds. Report a restore warning on exit.
    im_session_set_audio_volume(handle,0.f);
    if (error) wire::send(6,error);
    const auto stopped=im_session_stop(handle);
    im_session_destroy(handle);
    if (stopped!=0) return 5;
    return error ? 1 : 0;
}

// Exercise the actual anonymous pipe, framing, volume channel and shutdown without devices.
static int usb_fixture(bool soak=false) {
    DeviceInfo unpaired{}, unknown{};
    wcscpy_s(unpaired.udid,L"A001");
    wcscpy_s(unpaired.product_type,L"iPad");
    // Truncating the first code unit to a byte would turn this into A001.
    wcscpy_s(unknown.udid,L"\u0141001");
    for (;;) {
        wire::send(4,0,(1<<8)|Candidate);
        wire::send(4,1,(family(unpaired)<<8)|readiness(unpaired));
        wire::send(4,2,readiness(unknown));
        wire::send(5);
        int selected=wire::command();
        if (selected==102) continue;
        if (selected==255) return 0;
        if (selected!=128) return 3;
        break;
    }
    if (wire::stopped()) return 0;
    wire::send(8);
    if (soak) {
        std::vector<uint32_t> pixels(wire::soak_width*wire::soak_height,0xff30c090);
        const auto start=GetTickCount64();
        for (uint64_t i=0;!wire::stopped();++i) {
            const bool portrait=i/300%2;
            pixels[i%pixels.size()]^=0x00ffffff;
            wire::send(3,portrait ? wire::soak_height : wire::soak_width,portrait ? wire::soak_width : wire::soak_height,pixels.data());
            const auto next=start+(i+1)*1000/30;
            const auto now=GetTickCount64();
            if (next>now) Sleep(static_cast<DWORD>(next-now));
        }
        return 0;
    }
    std::vector<uint32_t> pixels(320*180,0xff30c090);
    for (int i=0;i<12;i++) {
        wire::send(3,i<6 ? 320 : 180,i<6 ? 180 : 320,pixels.data());
        Sleep(40);
    }
    while (wire::command()!=255) {}
    return 0;
}

int main(int argc,char** argv) {
    if (argc==2 && std::string(argv[1])=="--check-mixer") return MixerName().check() ? 0 : 1;
    wire::init();
    if (argc==2 && std::string(argv[1])=="--check-audio-status") {
        report_audio(false);
        report_audio(true);
        logging::write("wasapi endpoint_error=fixture");
        report_audio(true);
        logging::write("wasapi initialized mode=fixture");
        report_audio(true);
        logging::write("wasapi playback_started queue_frames=128");
        report_audio(true);
        report_audio(true);
        return 0;
    }
    if(argc==2 && std::string(argv[1])=="--fixture") return usb_fixture();
    if(argc==2 && std::string(argv[1])=="--soak") return usb_fixture(true);
    if(argc!=2 || std::string(argv[1])!="--usb" || wire::command()!=101) return 2;
    if(!SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)) return fail(1);
    if(im_initialize()!=0) return fail(1);
    int result=run();
    im_shutdown();
    return result;
}
