#pragma once
#include "devices.h"
#include <string>
#include <vector>

// One registry value for atomic updates. Environment overrides are process-local.
struct Settings {
    DWORD backend = 0;
    wchar_t endpoint[1024]{};
    static constexpr auto key = L"Software\\RackForge\\RF-ASIO";
    static Settings load() {
        Settings value{};
        DWORD bytes = sizeof value;
        if (RegGetValueW(HKEY_CURRENT_USER, key, L"PlaybackV1", RRF_RT_REG_BINARY, nullptr,
                         &value, &bytes) || bytes != sizeof value || value.backend > 2 ||
                         value.endpoint[1023]) return {};
        return value;
    }
    bool save() const {
        return RegSetKeyValueW(HKEY_CURRENT_USER, key, L"PlaybackV1", REG_BINARY,
                               this, sizeof(*this)) == ERROR_SUCCESS;
    }
};

struct Panel {
    Settings saved = Settings::load();
    std::vector<std::wstring> ids{L""};
    void populate(HWND window) {
        HWND mode = GetDlgItem(window, 103), output = GetDlgItem(window, 102);
        for (auto label : {L"WASAPI shared", L"WASAPI exclusive", L"WDM Kernel Streaming (experimental)"})
            SendMessageW(mode, CB_ADDSTRING, 0, LPARAM(label));
        SendMessageW(mode, CB_SETCURSEL, saved.backend, 0);
        SendMessageW(output, CB_ADDSTRING, 0, LPARAM(L"Windows default"));
        SendMessageW(output, CB_SETCURSEL, 0, 0);
        ComPtr<IMMDeviceEnumerator> devices;
        ComPtr<IMMDeviceCollection> outputs;
        UINT count = 0;
        if (FAILED(enumerator(devices)) ||
            FAILED(devices->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &outputs)) ||
            FAILED(outputs->GetCount(&count))) return;
        for (UINT i = 0; i < count; ++i) {
            ComPtr<IMMDevice> device;
            ComPtr<IPropertyStore> props;
            wchar_t* id = nullptr;
            PROPVARIANT name{};
            if (FAILED(outputs->Item(i, &device)) || FAILED(device->GetId(&id))) continue;
            if (SUCCEEDED(device->OpenPropertyStore(STGM_READ, &props)))
                props->GetValue(PKEY_Device_FriendlyName, &name);
            if (wcslen(id) < 1024) {
                auto item = SendMessageW(output, CB_ADDSTRING, 0, LPARAM(name.vt == VT_LPWSTR ? name.pwszVal : id));
                if (item >= 0) {
                    ids.emplace_back(id);
                    if (!_wcsicmp(saved.endpoint, id)) SendMessageW(output, CB_SETCURSEL, item, 0);
                }
            }
            PropVariantClear(&name);
            CoTaskMemFree(id);
        }
        if (*saved.endpoint && SendMessageW(output, CB_GETCURSEL, 0, 0) == 0)
            SendMessageW(output, CB_SETCURSEL, -1, 0);
    }
    static INT_PTR CALLBACK dialog(HWND window, UINT msg, WPARAM wp, LPARAM lp) {
        if (msg == WM_INITDIALOG) {
            SetWindowLongPtrW(window, DWLP_USER, lp);
            reinterpret_cast<Panel*>(lp)->populate(window);
            return TRUE;
        }
        if (msg != WM_COMMAND) return FALSE;
        if (LOWORD(wp) == IDCANCEL) { EndDialog(window, IDCANCEL); return TRUE; }
        if (LOWORD(wp) != IDOK) return FALSE;
        auto self = reinterpret_cast<Panel*>(GetWindowLongPtrW(window, DWLP_USER));
        auto index = SendDlgItemMessageW(window, 102, CB_GETCURSEL, 0, 0);
        auto mode = SendDlgItemMessageW(window, 103, CB_GETCURSEL, 0, 0);
        if (index < 0 || size_t(index) >= self->ids.size() || mode < 0) return TRUE;
        Settings selection{};
        selection.backend = DWORD(mode);
        wcscpy_s(selection.endpoint, self->ids[index].c_str());
        if (selection.backend == self->saved.backend && !_wcsicmp(selection.endpoint, self->saved.endpoint)) {
            EndDialog(window, IDCANCEL);
        } else if (selection.save()) EndDialog(window, IDOK);
        else MessageBoxW(window, L"Could not save playback settings.", L"RF-ASIO", MB_ICONERROR);
        return TRUE;
    }
    INT_PTR show() {
        HMODULE module = nullptr;
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                reinterpret_cast<LPCWSTR>(&dialog), &module)) return -1;
        return DialogBoxParamW(module, MAKEINTRESOURCEW(101), GetActiveWindow(), dialog, LPARAM(this));
    }
};
