#pragma once
#include <windows.h>
#include <cstdint>
#include <cstdio>
#include <fcntl.h>
#include <io.h>
#include <mutex>
#include <vector>

// Only this descriptor carries IPC. Discard upstream console diagnostics, including PINs.
namespace wire {
inline int pipe_fd = -1;
inline std::mutex writing;
inline void init() {
    pipe_fd = _dup(1);
    if (pipe_fd < 0 || _setmode(pipe_fd, _O_BINARY) < 0 ||
        _setmode(0, _O_BINARY) < 0 || !freopen("NUL","w",stdout)) _exit(3);
}
inline void send(uint32_t kind, uint32_t a=0, uint32_t b=0, const void* pixels=nullptr) {
    std::lock_guard guard(writing);
    uint32_t header[] = {kind,a,b};
    if (_write(pipe_fd, header, sizeof header) != sizeof header) _exit(4);
    if (pixels) {
        int size = int(a*b*4);
        if (_write(pipe_fd, pixels, size) != size) _exit(4);
    }
}
inline int command() {
    uint8_t c;
    return _read(0,&c,1)==1 ? c : 255;
}
// Exercise the actual anonymous pipe, framing, volume channel and shutdown without devices.
inline int fixture(bool usb) {
    if (usb) { send(4,0,3); send(5); if(command()!=128) return 3; }
    else { send(1); send(2,1234); }
    send(8);
    std::vector<uint32_t> pixels(320*180,0xff30c090);
    for (int i=0;i<12;i++) {
        send(3,i<6 ? 320 : 180,i<6 ? 180 : 320,pixels.data());
        Sleep(40);
    }
    while (command()!=255) {}
    return 0;
}
}
