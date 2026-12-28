#include <windows.h>
#include "settings.h"

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return 1;
    auto result = Panel{}.show();
    CoUninitialize();
    return result == -1 ? 1 : 0;
}
