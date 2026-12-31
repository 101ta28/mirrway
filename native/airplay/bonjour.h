// Use the installed Bonjour service on the same adapter as UxPlay.
// DNSServiceRegister uses the Windows DNS-SD ABI (see UxPlay lib/dns_sd).
typedef int32_t (WINAPI *mw_register_fn)(void **, uint32_t, uint32_t, const char *,
    const char *, const char *, const char *, uint16_t, uint16_t, const void *,
    void (WINAPI *)(void *, uint32_t, int32_t, const char *, const char *, const char *, void *), void *);
typedef void (WINAPI *mw_release_fn)(void *);

typedef struct {
    HMODULE dll;
    mw_release_fn release;
    void *audio;
    void *video;
} mw_bonjour;

static void mw_unregister(mw_bonjour *b) {
    if (b->audio) b->release(b->audio);
    if (b->video) b->release(b->video);
    if (b->dll) FreeLibrary(b->dll);
    memset(b, 0, sizeof(*b));
}

extern uint32_t mw_interface_index(void);

static int mw_register_pair(mw_bonjour *b, const char *audio, const char *video,
                            unsigned short audio_port, unsigned short video_port,
                            const mdnsd_txt_t *raop, const mdnsd_txt_t *airplay) {
    uint32_t index = mw_interface_index();
    if (!index) return 0;
    b->dll = LoadLibraryExW(L"dnssd.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!b->dll) return 0;
    mw_register_fn reg = (mw_register_fn)GetProcAddress(b->dll, "DNSServiceRegister");
    b->release = (mw_release_fn)GetProcAddress(b->dll, "DNSServiceRefDeallocate");
    if (reg && b->release &&
        !reg(&b->audio, 0, index, audio, "_raop._tcp", "local.", NULL,
             htons(audio_port), raop->length, raop->bytes, NULL, NULL) &&
        !reg(&b->video, 0, index, video, "_airplay._tcp", "local.", NULL,
             htons(video_port), airplay->length, airplay->bytes, NULL, NULL))
        return 1;
    mw_unregister(b);
    return 0;
}
