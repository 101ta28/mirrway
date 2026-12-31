#include "Protocol/QuickTimePacket.h"

extern "C" int classify_sample(const std::uint8_t* data, std::size_t len) noexcept {
    try {
        iPhoneMirror::quicktime::StreamDecoder decoder;
        const auto packets = decoder.push({data, len});
        if (packets.size() != 1 || decoder.buffered_bytes()) return -1;
        if (packets.front().is_video_sample()) return 1;
        if (packets.front().is_audio_sample()) return 2;
        return 0;
    } catch (...) {
        return -1;
    }
}
