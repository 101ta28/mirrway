param([switch]$PrepareOnly)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/../..").Path
Set-Location $root
$revision='026f9ba0a59d41002958e32f594c50d4be12c687'
if ((git -C target/UxPlay rev-parse HEAD) -ne $revision) {throw 'Wrong UxPlay revision'}
$src=Join-Path $root target/receiver-src
[IO.Directory]::CreateDirectory($src) | Out-Null
git -C target/UxPlay archive --format=tar -o ../receiver.tar $revision
if ($LASTEXITCODE) {throw 'git archive failed'}
tar.exe -xf target/receiver.tar -C $src
if ($LASTEXITCODE) {throw 'archive extraction failed'}
Copy-Item native/airplay/adapter.cpp,native/wire.hpp,native/audio_session.hpp,native/mirrway.rc -Destination $src
function Edit-ReceiverSource($file,$changes) {
    $path=Join-Path $src $file
    $s=[IO.File]::ReadAllText($path).Replace([string][char]13,'')
    foreach($pair in $changes.GetEnumerator()){
        $key=$pair.Key.Replace([string][char]13,'')
        if(!$s.Contains($key)){throw "Missing anchor $key"}
        $s=$s.Replace($key,$pair.Value.Replace([string][char]13,''))
    }
    [IO.File]::WriteAllText($path,$s)
}
Edit-ReceiverSource 'CMakeLists.txt' @{
    'set ( CMAKE_CXX_STANDARD 11 )'='set ( CMAKE_CXX_STANDARD 17 )'
    'add_executable( uxplay uxplay.cpp )'='enable_language(RC)
add_executable( uxplay uxplay.cpp adapter.cpp mirrway.rc )
target_link_libraries( uxplay ole32 )'
}
Edit-ReceiverSource 'uxplay.cpp' @{
    'int main (int argc, char *argv[]) {'='int receiver_main (int argc, char *argv[]) {'
    'config_file = find_uxplay_config_file();'='config_file.clear();'
    'static void main_loop()  {'='extern "C" void mw_ready(void (*)());
extern "C" void mw_prompt(const char*);
extern "C" void mw_end();
extern "C" int mw_allowed();
extern "C" void mw_discovery_error();
static void main_loop()  {'
    '    g_main_loop_run(loop);'='    mw_ready([]{CtrlHandler(CTRL_C_EVENT);});
    g_main_loop_run(loop);'
    "    cleanup();`n}`n `nstatic void cleanup() {"="    cleanup();`n    return 0;`n}`n `nstatic void cleanup() {"
    '    int margin = 10;'='    mw_prompt(pin); return;
    int margin = 10;'
    '    if (open_connections == 0) {'='    if (open_connections == 0) {
        mw_end();'
    '    case RESET_TYPE_RTP_SHUTDOWN:'='    case RESET_TYPE_RTP_SHUTDOWN:
        mw_end();'

    'audio_decode_struct *data) {'='audio_decode_struct *data) {
    if (!mw_allowed()) return;'
    'video_decode_struct *data) {'='video_decode_struct *data) {
    if (!mw_allowed()) return;'
    '    audio_renderer_set_volume(gst_volume);'='    /* local gain applied by audio renderer */'
    '    if (register_dnssd()) {'='    if (register_dnssd()) {
        mw_discovery_error();
        exit(5);'
}
Edit-ReceiverSource 'lib/raop_handlers.h' @{
    'pin_4 = 1234;'='exit(6);'
    'if (conn->authenticated && raop->random_pw) {'='if (conn->authenticated && raop->random_pw) {
                    extern void mw_authenticated(void);
                    mw_authenticated();'
}
Edit-ReceiverSource 'renderers/video_renderer.c' @{
    '    case GST_MESSAGE_ERROR: {'='    case GST_MESSAGE_ERROR: {
        extern void mw_video_error(void);
        mw_video_error();'
    '            g_assert (renderer_type[i]->pipeline);'='            g_assert (renderer_type[i]->pipeline);
            extern void mw_sink(GstElement*);
            mw_sink(renderer_type[i]->pipeline);'
}
Edit-ReceiverSource 'renderers/audio_renderer.c' @{
    '    if (!render_audio) return;'='    if (!render_audio || !data || !data_len || *data_len <= 0) return;
    extern int mw_audio_failed(void);
    if (mw_audio_failed()) return;
    extern int mw_volume(void);
    double gain=mw_volume()/100.0;
    if (volume_level != gain) audio_renderer_set_volume(gain);'
    '        gst_app_src_push_buffer(GST_APP_SRC(renderer->appsrc), buffer);'='        extern void mw_audio(int);
        GstFlowReturn result=gst_app_src_push_buffer(GST_APP_SRC(renderer->appsrc), buffer);
        if (result == GST_FLOW_OK) mw_audio(1);
        else if (result != GST_FLOW_FLUSHING && result != GST_FLOW_EOS) mw_audio(0);'
    '        logger_log(logger, LOGGER_ERR, "*** ERROR invalid  audio frame'='        gst_buffer_unref(buffer);
        logger_log(logger, LOGGER_ERR, "*** ERROR invalid  audio frame'
    '        if (renderer->appsrc) {
            gst_app_src_end_of_stream (GST_APP_SRC(renderer->appsrc));
        }
        gst_bus_set_flushing(bus, TRUE);
        gst_element_set_state (renderer->pipeline, GST_STATE_READY);
        g_main_loop_quit( (GMainLoop *) loop);'='        /* The active renderer can be NULL or change while an error is queued. */
        if (renderer && renderer->bus != bus) return TRUE;
        gst_bus_set_flushing(bus, TRUE);
        for (int i = 0; i < NFORMATS; ++i) {
            if (renderer_type[i] && renderer_type[i]->bus == bus) {
                gst_element_set_state(renderer_type[i]->pipeline, GST_STATE_READY);
                break;
            }
        }
        /* Keep the video session alive if only the audio sink failed. */
        extern void mw_audio(int);
        mw_audio(0);'
}
Copy-Item native/airplay/bonjour.h -Destination (Join-Path $src lib/mdnsd)
Edit-ReceiverSource 'lib/mdnsd/dnssd_mdnsd.c' @{
    'typedef struct dnssd_private_s {'='#include "bonjour.h"
typedef struct dnssd_private_s {
    mw_bonjour bonjour;'
    '    ret = mdnsd_start(dnssd->mdnsd);'='    // UxPlay registers RAOP first. Publish both records together.
    if (!dnssd->airplay_registered || !dnssd->raop_registered) return 0;
    char audio[MDNSD_MAX_NAME];
    char video[MDNSD_MAX_NAME];
    snprintf(audio, sizeof(audio), "%s", dnssd->raop_name);
    snprintf(video, sizeof(video), "%s", dnssd->airplay_name);
    audio[strlen(audio) - strlen("._raop._tcp.local")] = 0;
    video[strlen(video) - strlen("._airplay._tcp.local")] = 0;
    if (dnssd->bonjour.dll || mw_register_pair(&dnssd->bonjour, audio, video,
        dnssd->raop_port, dnssd->airplay_port, &dnssd->raop_record, &dnssd->airplay_record)) return 0;
    ret = mdnsd_start(dnssd->mdnsd);'
    '    if (dnssd->airplay_registered) {'='    mw_unregister(&dnssd->bonjour);
    if (dnssd->airplay_registered) {'
    '    if (dnssd->raop_registered) {'='    mw_unregister(&dnssd->bonjour);
    if (dnssd->raop_registered) {'
}
# Winsock expects DWORD options. A one-byte TTL can leave multicast at
# the provider default. Repeat the first announcement if a client missed it.
Edit-ReceiverSource 'lib/mdnsd/mdnsd.c' @{
    'pCurr->IfType != IF_TYPE_SOFTWARE_LOOPBACK &&'='(pCurr->IfType == IF_TYPE_ETHERNET_CSMACD || pCurr->IfType == IF_TYPE_IEEE80211) &&
                !(pCurr->Flags & IP_ADAPTER_NO_MULTICAST) &&'
    '    if (iface_addr) {
        struct in_addr iface;'='    if (!iface_addr) { CLOSESOCKET(fd); return -1; }
    {
        struct in_addr iface;'
    '        setsockopt(fd, IPPROTO_IP, IP_MULTICAST_IF, (const char *) &iface, sizeof(iface));'='        if (setsockopt(fd, IPPROTO_IP, IP_MULTICAST_IF, (const char *) &iface, sizeof(iface)) == SOCKET_ERROR) {
            int error = SOCKET_GET_ERROR();
            CLOSESOCKET(fd);
            return -error;
        }'
    '        if (iface_addr) {
            mreq.imr_interface.s_addr = htonl(INADDR_ANY);
            if (setsockopt(fd, IPPROTO_IP, IP_ADD_MEMBERSHIP,
                           (const char *) &mreq, sizeof(mreq)) == 0) {
                return fd;
            }
        }'='        /* Do not switch to a different network if joining this one failed. */'
    'static uint32_t mdns_get_default_ipv4(void)'='static uint32_t mdns_get_default_ipv4(uint32_t *index)'
    'mdnsd->ipv4_addr = mdns_get_default_ipv4();'='mdnsd->ipv4_addr = mdns_get_default_ipv4(NULL);'
    'addr = sockaddr_ipv4->sin_addr.s_addr;'='if (index) *index = pCurr->IfIndex;
                    addr = sockaddr_ipv4->sin_addr.s_addr;'
    'static int mdns_get_default_ipv6('='uint32_t mw_interface_index(void) {
    uint32_t index = 0;
    mdns_get_default_ipv4(&index);
    return index;
}
static int mdns_get_default_ipv6('
    'unsigned char ttl = 255;'='DWORD ttl = 255;'
    'unsigned char loop = 1;'='DWORD loop = 1;'
    '    setsockopt(fd, IPPROTO_IP, IP_MULTICAST_TTL, (const char *) &ttl, sizeof(ttl));'='    if (setsockopt(fd, IPPROTO_IP, IP_MULTICAST_TTL, (const char *) &ttl, sizeof(ttl)) == SOCKET_ERROR) {
        int error = SOCKET_GET_ERROR();
        CLOSESOCKET(fd);
        return -error;
    }'
    '    char host_name[MDNSD_MAX_NAME];'='    ULONGLONG repeat_at;
    uint32_t repeat_ttl;
    char host_name[MDNSD_MAX_NAME];'
    '        running = mdnsd->running;'='        running = mdnsd->running;
        if (running && mdnsd->repeat_at && GetTickCount64() >= mdnsd->repeat_at) {
            mdnsd->repeat_at = 0;
            if (mdnsd->airplay.registered && mdnsd->raop.registered)
                mdns_announce_locked(mdnsd, mdnsd->repeat_ttl);
        }'
    '    mdns_announce_locked(mdnsd, ttl);'='    mdns_announce_locked(mdnsd, ttl);
    mdnsd->repeat_ttl = ttl;
    mdnsd->repeat_at = ttl ? GetTickCount64() + 1000 : 0;'
}
if ($PrepareOnly) {
    Write-Output "Prepared UxPlay $revision with mirrway adapters in target/receiver-src"
    return
}
$env:MSYSTEM='UCRT64'
$env:CHERE_INVOKING='1'
$env:HOME='/home/build'
$env:TEMP=(Resolve-Path target/msys64/tmp).Path
$env:TMP=$env:TEMP
target/msys64/usr/bin/bash.exe -lc 'set -e; cmake -S target/receiver-src -B target/receiver-build -G Ninja -DNO_MARCH_NATIVE=ON -DUSE_DNS_SD=OFF -DCMAKE_BUILD_TYPE=Release; cmake --build target/receiver-build --parallel 3'
if ($LASTEXITCODE) {throw 'AirPlay helper build failed'}
