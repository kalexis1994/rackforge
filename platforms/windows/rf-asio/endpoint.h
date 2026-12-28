#pragma once
#include <cstdio>
#include <mmdeviceapi.h>
#include <portaudio.h>
#include <pa_win_wasapi.h>

// PortAudio owns the IMMDevice. Only the ID returned by GetId is ours.
inline PaDeviceIndex endpoint(const PaHostApiInfo& api, bool list = false) {
    wchar_t id[1024]{};
    DWORD length = GetEnvironmentVariableW(L"RF_ASIO_ENDPOINT", id, 1024);
    if (length >= 1024) return paNoDevice;
    if (!length && !list) return api.defaultOutputDevice;
    for (int i = 0; i < Pa_GetDeviceCount(); ++i) {
        auto info = Pa_GetDeviceInfo(i);
        void* raw = nullptr;
        if (!info || info->maxOutputChannels < 2 ||
            PaWasapi_GetIMMDevice(i, &raw) != paNoError || !raw) continue;
        wchar_t* current = nullptr;
        if (FAILED(static_cast<IMMDevice*>(raw)->GetId(&current))) continue;
        if (list) printf("%c %s (%d ch, %.0f Hz)\n  %ls\n",
                         i == api.defaultOutputDevice ? '*' : ' ', info->name,
                         info->maxOutputChannels, info->defaultSampleRate, current);
        bool match = !_wcsicmp(id, current);
        CoTaskMemFree(current);
        if (match && !list) return i;
    }
    return paNoDevice;
}
