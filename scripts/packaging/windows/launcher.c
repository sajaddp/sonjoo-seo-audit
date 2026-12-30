#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <shellapi.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

static int failure(const wchar_t *message, BOOL show_browser) {
    if (show_browser) {
        MessageBoxW(NULL, message, L"Sonjoo", MB_OK | MB_ICONERROR);
    }
    return 1;
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE previous, PWSTR args, int show) {
    const wchar_t cli_name[] = L"resources\\sonjoo.exe";
    wchar_t cli[MAX_PATH * 2], browser[5];
    wchar_t command[] = L"sonjoo.exe desktop";
    BOOL show_browser = GetEnvironmentVariableW(L"BROWSER", browser, ARRAYSIZE(browser)) != 4
        || wcscmp(browser, L"none") != 0;

    (void)instance;
    (void)previous;
    (void)args;
    (void)show;

    DWORD length = GetModuleFileNameW(NULL, cli, ARRAYSIZE(cli));
    if (!length || length >= ARRAYSIZE(cli)) {
        return failure(L"Could not locate the Sonjoo folder.", show_browser);
    }
    wchar_t *name = wcsrchr(cli, L'\\');
    if (!name || ARRAYSIZE(cli) - (size_t)(name + 1 - cli) < ARRAYSIZE(cli_name)) {
        return failure(L"Could not locate the Sonjoo folder.", show_browser);
    }
    memcpy(name + 1, cli_name, sizeof(cli_name));

    SECURITY_ATTRIBUTES security = {sizeof(security), NULL, TRUE};
    HANDLE input = CreateFileW(L"NUL", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
        &security, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    HANDLE read_output = NULL, write_output = NULL;
    PROCESS_INFORMATION process = {0};
    STARTUPINFOW settings = {0};
    settings.cb = sizeof(settings);
    settings.dwFlags = STARTF_USESTDHANDLES;
    settings.hStdInput = input;

    BOOL started = FALSE;
    if (input != INVALID_HANDLE_VALUE
        && CreatePipe(&read_output, &write_output, &security, 16384)
        && SetHandleInformation(read_output, HANDLE_FLAG_INHERIT, 0)
        && SetEnvironmentVariableW(L"BROWSER", L"none")) {
        settings.hStdOutput = write_output;
        settings.hStdError = write_output;
        started = CreateProcessW(cli, command, NULL, NULL, TRUE, CREATE_NO_WINDOW,
            NULL, NULL, &settings, &process);
    }
    if (input != INVALID_HANDLE_VALUE) {
        CloseHandle(input);
    }
    if (write_output) {
        CloseHandle(write_output);
    }
    if (!started) {
        if (read_output) {
            CloseHandle(read_output);
        }
        return failure(L"Could not start Sonjoo. Extract the entire ZIP and keep Sonjoo.exe next to the resources folder.", show_browser);
    }

    DWORD exit_code = 1;
    if (WaitForSingleObject(process.hProcess, 20000) == WAIT_OBJECT_0) {
        GetExitCodeProcess(process.hProcess, &exit_code);
    } else {
        TerminateProcess(process.hProcess, 1);
    }
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);

    char output[4096] = {0};
    DWORD available = 0, count = 0;
    if (PeekNamedPipe(read_output, NULL, 0, NULL, &available, NULL) && available) {
        DWORD limit = (DWORD)sizeof(output) - 1;
        ReadFile(read_output, output, available < limit ? available : limit, &count, NULL);
        output[count] = '\0';
    }
    CloseHandle(read_output);

    if (exit_code) {
        wchar_t detail[4096];
        if (output[0] && MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, output, -1,
            detail, ARRAYSIZE(detail))) {
            return failure(detail, show_browser);
        }
        return failure(L"Sonjoo could not start its dashboard.", show_browser);
    }
    if (!show_browser) {
        return 0;
    }

    // Let the CLI manage the daemon and open only the loopback URL it reports.
    // ShellExecute uses the browser association without starting a command shell.
    const char prefix[] = "Sonjoo dashboard is running at http://127.0.0.1:";
    if (strncmp(output, prefix, sizeof(prefix) - 1) != 0) {
        return failure(L"Sonjoo did not report a dashboard address.", show_browser);
    }
    const char *port_start = output + sizeof(prefix) - 1;
    char *port_end = NULL;
    unsigned long port = strtoul(port_start, &port_end, 10);
    if (*port_start < '0' || *port_start > '9' || port == 0 || port > 65535
        || (*port_end && *port_end != '\r' && *port_end != '\n')) {
        return failure(L"Sonjoo reported an invalid dashboard address.", show_browser);
    }
    wchar_t url[48];
    if (swprintf(url, ARRAYSIZE(url), L"http://127.0.0.1:%lu", port) < 0) {
        return failure(L"Sonjoo reported an invalid dashboard address.", show_browser);
    }
    HRESULT com = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    INT_PTR opened = (INT_PTR)ShellExecuteW(NULL, L"open", url, NULL, NULL, SW_SHOWNORMAL);
    if (SUCCEEDED(com)) {
        CoUninitialize();
    }
    if (opened <= 32) {
        wchar_t message[128];
        swprintf(message, ARRAYSIZE(message), L"Open the dashboard in your browser at %ls", url);
        return failure(message, show_browser);
    }
    return 0;
}
