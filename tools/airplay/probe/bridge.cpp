#include <cstdint>
#ifdef _MSC_VER
using ssize_t = std::intptr_t;
#endif
#include "raop.h"

// Keep the upstream structs on the C++ side. This fixture never starts a listener.
using Sink = void (*)(void*, uint64_t, int, const unsigned char*, int, uint64_t);
struct Context {
    Sink sink;
    void* receiver;
    uint64_t generation;
};

static void video(void* cls, raop_ntp_t*, video_decode_struct* packet) {
    auto& ctx = *static_cast<Context*>(cls);
    if (packet && !packet->is_h265)
        ctx.sink(ctx.receiver, ctx.generation, 0, packet->data, packet->data_len, packet->ntp_time_local);
}

static void audio(void* cls, raop_ntp_t*, audio_decode_struct* packet) {
    auto& ctx = *static_cast<Context*>(cls);
    if (packet && packet->ct == 8)
        ctx.sink(ctx.receiver, ctx.generation, 8, packet->data, packet->data_len, packet->ntp_time_local);
}

static void disconnected(void* cls) {
    auto& ctx = *static_cast<Context*>(cls);
    ctx.sink(ctx.receiver, ctx.generation, -1, nullptr, 0, 0);
}

extern "C" void simulate(Sink sink, void* receiver, uint64_t generation, bool stop) {
    Context ctx{sink, receiver, generation};
    raop_callbacks_t callbacks{};
    callbacks.cls = &ctx;
    callbacks.video_process = video;
    callbacks.audio_process = audio;
    callbacks.conn_destroy = disconnected;
    if (stop) {
        callbacks.conn_destroy(callbacks.cls);
        return;
    }
    unsigned char bytes[] = {1, 2, 3};
    video_decode_struct v{};
    v.data = bytes;
    v.data_len = sizeof(bytes);
    v.ntp_time_local = 1000000000;
    callbacks.video_process(callbacks.cls, nullptr, &v);
    audio_decode_struct a{};
    a.data = bytes;
    a.ct = 8;
    a.data_len = sizeof(bytes);
    a.ntp_time_local = 1010000000;
    callbacks.audio_process(callbacks.cls, nullptr, &a);

    // Unsupported codecs, malformed lengths and missing buffers must not reach the consumer.
    v.is_h265 = true;
    callbacks.video_process(callbacks.cls, nullptr, &v);
    a.ct = 99;
    callbacks.audio_process(callbacks.cls, nullptr, &a);
    a.ct = 8;
    a.data_len = -1;
    callbacks.audio_process(callbacks.cls, nullptr, &a);
    a.data_len = 1 << 28;
    callbacks.audio_process(callbacks.cls, nullptr, &a);
    a.data_len = 3;
    a.data = nullptr;
    callbacks.audio_process(callbacks.cls, nullptr, &a);
}
