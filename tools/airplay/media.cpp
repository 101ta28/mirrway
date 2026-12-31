#include <gst/app/gstappsink.h>
#include <gst/gst.h>
#include <cstdio>
#include <cmath>
#include <gst/app/gstappsrc.h>
#include <fdk-aac/aacenc_lib.h>
#include "audio_renderer.h"

// The GStreamer FDK element does not expose ELD. Generate raw access units
// using the SDK, with the same 480-sample geometry as the upstream renderer.
static bool feed_eld(GstAppSrc* source) {
    HANDLE_AACENCODER enc = nullptr;
    if (aacEncOpen(&enc, 0, 2) != AACENC_OK) return false;
    bool ok = aacEncoder_SetParam(enc, AACENC_AOT, AOT_ER_AAC_ELD) == AACENC_OK &&
              aacEncoder_SetParam(enc, AACENC_SAMPLERATE, 44100) == AACENC_OK &&
              aacEncoder_SetParam(enc, AACENC_CHANNELMODE, MODE_2) == AACENC_OK &&
              aacEncoder_SetParam(enc, AACENC_GRANULE_LENGTH, 480) == AACENC_OK &&
              aacEncoder_SetParam(enc, AACENC_BITRATE, 128000) == AACENC_OK &&
              aacEncoder_SetParam(enc, AACENC_TRANSMUX, TT_MP4_RAW) == AACENC_OK &&
              aacEncEncode(enc, nullptr, nullptr, nullptr, nullptr) == AACENC_OK;
    INT_PCM pcm[960];
    unsigned char encoded[4096];
    void *input = pcm, *output = encoded;
    int in_id = IN_AUDIO_DATA, in_size = sizeof(pcm), in_stride = sizeof(INT_PCM);
    int out_id = OUT_BITSTREAM_DATA, out_size = sizeof(encoded), out_stride = 1;
    AACENC_BufDesc in{1, &input, &in_id, &in_size, &in_stride};
    AACENC_BufDesc out{1, &output, &out_id, &out_size, &out_stride};
    for (int frame = 0; ok && frame < 16; ++frame) {
        for (int i = 0; i < 480; ++i) {
            pcm[2*i] = pcm[2*i+1] = static_cast<INT_PCM>(
                12000 * std::sin((frame * 480 + i) * 440 * 6.283185307 / 44100));
        }
        AACENC_InArgs args{960, 0};
        AACENC_OutArgs result{};
        ok = aacEncEncode(enc, &in, &out, &args, &result) == AACENC_OK &&
             result.numInSamples == 960 && result.numOutBytes > 0 && result.numOutBytes <= out_size;
        if (!ok) break;
        auto* buffer = gst_buffer_new_allocate(nullptr, result.numOutBytes, nullptr);
        gst_buffer_fill(buffer, 0, encoded, result.numOutBytes);
        GST_BUFFER_PTS(buffer) = gst_util_uint64_scale(frame * 480, GST_SECOND, 44100);
        ok = gst_app_src_push_buffer(source, buffer) == GST_FLOW_OK;
    }
    aacEncClose(&enc);
    return ok && gst_app_src_end_of_stream(source) == GST_FLOW_OK;
}

// Synthetic pipelines terminate at appsink. No device, output file or network sink.
static bool check(const char* name, const char* description, bool video,
                  size_t expected) {
    GError* error = nullptr;
    GstElement* pipeline = gst_parse_launch(description, &error);
    if (error || !pipeline) {
        std::fprintf(stderr, "%s: %s\n", name, error ? error->message : "no pipeline");
        g_clear_error(&error);
        if (pipeline) gst_object_unref(pipeline);
        return false;
    }
    GstElement* sink = gst_bin_get_by_name(GST_BIN(pipeline), "output");
    GstBus* bus = gst_element_get_bus(pipeline);
    bool valid = sink && gst_element_set_state(pipeline, GST_STATE_PLAYING) != GST_STATE_CHANGE_FAILURE;
    if (auto* source = gst_bin_get_by_name(GST_BIN(pipeline), "eld")) {
        valid = valid && feed_eld(GST_APP_SRC(source));
        gst_object_unref(source);
    }
    size_t count = 0;
    bool signal = false;
    // 320x180 I420 frames or stereo interleaved S16LE samples at 44.1 kHz.
    const size_t stride = video ? 320 * 180 * 3 / 2 : 4;
    while (valid && count <= expected) {
        GstSample* sample = gst_app_sink_try_pull_sample(GST_APP_SINK(sink), 5 * GST_SECOND);
        if (!sample) {
            valid = gst_app_sink_is_eos(GST_APP_SINK(sink));
            break;
        }
        GstBuffer* buffer = gst_sample_get_buffer(sample);
        GstMapInfo map{};
        valid = buffer && gst_buffer_map(buffer, &map, GST_MAP_READ);
        if (valid) {
            valid = map.size && map.size % stride == 0 && (!video || map.size == stride);
            count += map.size / stride;
            for (size_t i = 0; !signal && i < (video ? 320 * 180 : map.size); ++i) {
                if (map.data[i] > (video ? 128 : 0)) signal = true;
            }
            gst_buffer_unmap(buffer, &map);
        }
        gst_sample_unref(sample);
    }
    // Require EOS as well as valid samples. A failed pipeline can produce partial output.
    GstMessage* message = gst_bus_timed_pop_filtered(bus, GST_SECOND,
        static_cast<GstMessageType>(GST_MESSAGE_EOS | GST_MESSAGE_ERROR));
    if (message && GST_MESSAGE_TYPE(message) == GST_MESSAGE_ERROR) {
        gst_message_parse_error(message, &error, nullptr);
        std::fprintf(stderr, "%s: %s\n", name, error->message);
        g_clear_error(&error);
    }
    valid = valid && signal && count == expected &&
            message && GST_MESSAGE_TYPE(message) == GST_MESSAGE_EOS;
    if (message) gst_message_unref(message);
    gst_element_set_state(pipeline, GST_STATE_NULL);
    gst_object_unref(bus);
    if (sink) gst_object_unref(sink);
    gst_object_unref(pipeline);
    std::printf("%s %s: %zu %s\n", valid ? "PASS" : "FAIL", name, count,
                video ? "frames" : "stereo sample frames");
    return valid;
}

int main() {
    // Run the pinned receiver's own plugin checks without starting its server.
    if (!gstreamer_init()) return 1;
    std::puts("PASS UxPlay gstreamer_init");
    bool ok = check("H.264",
        "videotestsrc num-buffers=12 pattern=ball ! "
        "video/x-raw,format=I420,width=320,height=180,framerate=30/1 ! "
        "openh264enc ! h264parse ! avdec_h264 ! video/x-raw,format=I420 ! "
        "appsink name=output sync=false max-buffers=4", true, 12);
    ok &= check("AAC-ELD",
        "appsrc name=eld format=time ! audio/mpeg,mpegversion=4,channels=2,rate=44100,"
        "stream-format=raw,codec_data=(buffer)f8e85000 ! avdec_aac ! "
        "audioconvert ! audio/x-raw,format=S16LE,layout=interleaved,rate=44100,channels=2 ! "
        "appsink name=output sync=false max-buffers=4", false, 7680);
    // The pinned FDK encoder emits two extra 1024-sample frames for delay and padding.
    ok &= check("AAC-LC",
        "audiotestsrc num-buffers=16 samplesperbuffer=1024 wave=sine ! "
        "audio/x-raw,rate=44100,channels=2 ! audioconvert ! fdkaacenc ! "
        "audio/mpeg,mpegversion=4,stream-format=raw,profile=lc ! avdec_aac ! "
        "audioconvert ! audio/x-raw,format=S16LE,layout=interleaved,rate=44100,channels=2 ! "
        "appsink name=output sync=false max-buffers=4", false, 18432);
    ok &= check("ALAC",
        "audiotestsrc num-buffers=16 samplesperbuffer=1024 wave=sine ! "
        "audio/x-raw,rate=44100,channels=2 ! audioconvert ! avenc_alac ! avdec_alac ! "
        "audioconvert ! audio/x-raw,format=S16LE,layout=interleaved,rate=44100,channels=2 ! "
        "appsink name=output sync=false max-buffers=4", false, 16384);
    return ok ? 0 : 1;
}
