#pragma once
#include <windows.h>
#include <audioclient.h>
#include <audiopolicy.h>
#include <mmdeviceapi.h>
#include <wrl/client.h>

// Both receivers play through the process-local default WASAPI session.
// Keep the control alive while the renderer starts. Naming must never block playback on error.
class MixerName {
    HRESULT init = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    Microsoft::WRL::ComPtr<IAudioSessionControl> control;
public:
    MixerName() = default;
    MixerName(const MixerName&) = delete;
    MixerName& operator=(const MixerName&) = delete;
    ~MixerName() {
        control.Reset();
        if (SUCCEEDED(init)) CoUninitialize();
    }

    bool apply() {
        if (control) return true;
        if (FAILED(init) && init != RPC_E_CHANGED_MODE) return false;
        Microsoft::WRL::ComPtr<IMMDeviceEnumerator> devices;
        Microsoft::WRL::ComPtr<IMMDevice> device;
        Microsoft::WRL::ComPtr<IAudioSessionManager> manager;
        Microsoft::WRL::ComPtr<IAudioSessionControl> session;
        if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                    IID_PPV_ARGS(devices.GetAddressOf()))) ||
            FAILED(devices->GetDefaultAudioEndpoint(eRender, eMultimedia, &device)) ||
            FAILED(device->Activate(__uuidof(IAudioSessionManager), CLSCTX_ALL, nullptr,
                                    reinterpret_cast<void**>(manager.GetAddressOf()))) ||
            FAILED(manager->GetAudioSessionControl(nullptr, 0, &session)) ||
            FAILED(session->SetDisplayName(L"mirrway", nullptr))) return false;
        control = session;
        return true;
    }

    // A restarted renderer may have opened a different default endpoint.
    bool refresh() {
        control.Reset();
        return apply();
    }

    // Local smoke test: read the name back without starting a receiver or playing audio.
    bool check() {
        if (!apply() || !refresh()) return false;
        LPWSTR name = nullptr;
        const bool ok = SUCCEEDED(control->GetDisplayName(&name)) && name && !wcscmp(name, L"mirrway");
        CoTaskMemFree(name);
        return ok;
    }
};
