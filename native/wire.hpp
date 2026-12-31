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
// Discard queued volume updates when only cancellation matters.
inline bool stopped() {
    DWORD available=0;
    if (!PeekNamedPipe(GetStdHandle(STD_INPUT_HANDLE),nullptr,0,nullptr,&available,nullptr)) return true;
    for (DWORD i=0; i<available; ++i) if (command()>100) return true;
    return false;
}
inline constexpr int soak_width = 1280;
inline constexpr int soak_height = 720;
}
