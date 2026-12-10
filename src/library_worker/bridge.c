/* Platform glue for libopenconnect's C variadic callback and terminal input. */
#ifdef _WIN32
#include <winsock2.h>
#else
#define _POSIX_C_SOURCE 200809L
#endif
#include "openconnect.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#ifdef _WIN32
#include <windows.h>
static SOCKET command_socket = INVALID_SOCKET;
static HANDLE cancellation;

static BOOL WINAPI on_control(DWORD event)
{
    if (event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT)
        return FALSE;
    SetEvent(cancellation);
    const char command = OC_CMD_CANCEL;
    send(command_socket, &command, 1, 0);
    return TRUE;
}

int ez_cancelled(void)
{
    return cancellation && WaitForSingleObject(cancellation, 0) == WAIT_OBJECT_0;
}
#else
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <termios.h>
#include <unistd.h>

static volatile sig_atomic_t command_fd = -1;
static volatile sig_atomic_t cancelled;

static void on_signal(int signal_number)
{
    (void)signal_number;
    int previous_errno = errno;
    cancelled = 1;
    const char command = OC_CMD_CANCEL;
    if (command_fd >= 0) {
        ssize_t written;
        do {
            written = write(command_fd, &command, 1);
        } while (written < 0 && errno == EINTR);
    }
    errno = previous_errno;
}

int ez_cancelled(void)
{
    return cancelled != 0;
}
#endif

int ez_setup_cancellation(struct openconnect_info *vpn)
{
#ifdef _WIN32
    command_socket = openconnect_setup_cmd_pipe(vpn);
    if (command_socket == INVALID_SOCKET)
        return -1;
    cancellation = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!cancellation)
        return -1;
    return SetConsoleCtrlHandler(on_control, TRUE) ? 0 : -1;
#else
    command_fd = openconnect_setup_cmd_pipe(vpn);
    if (command_fd < 0)
        return -1;
    struct sigaction action = {0};
    sigemptyset(&action.sa_mask);
    action.sa_handler = on_signal;
    if (sigaction(SIGINT, &action, NULL) || sigaction(SIGTERM, &action, NULL))
        return -1;
    action.sa_handler = SIG_IGN;
    return sigaction(SIGPIPE, &action, NULL);
#endif
}

void ez_finish_cancellation(void)
{
#ifdef _WIN32
    SetConsoleCtrlHandler(on_control, FALSE);
    /* The handler runs in another thread. Leave the event handle valid
     * until process exit, even if a callback is already in flight. */
#else
    command_fd = -1;
#endif
}

/* Reserve frame delimiters for the session worker and trusted script wrapper. */
static void progress(void *context, int level, const char *format, ...)
{
    (void)context;
    (void)level;
    char buffer[8192];
    va_list args;
    va_start(args, format);
    int length = vsnprintf(buffer, sizeof(buffer), format, args);
    va_end(args);
    if (length < 0)
        return;
    size_t count = (size_t)length < sizeof(buffer) ? (size_t)length : sizeof(buffer) - 1;
    for (size_t i = 0; i < count; ++i) {
        unsigned char byte = (unsigned char)buffer[i];
        if ((byte < 32 && byte != '\n' && byte != '\r' && byte != '\t' && byte != 27)
            || byte == 127)
            buffer[i] = '?';
    }
    fwrite(buffer, 1, count, stderr);
    fflush(stderr);
}

struct openconnect_info *ez_vpn_new(openconnect_validate_peer_cert_vfn certificate,
                                    openconnect_process_auth_form_vfn form,
                                    void *context)
{
    return openconnect_vpninfo_new("AnyConnect-compatible OpenConnect VPN Agent",
                                   certificate, NULL, form, progress, context);
}

/* Announce the request only when the GUI can reply without echoing input. */
static int emit_request(const char *prompt, const unsigned char *frame, size_t frame_len)
{
    return fputs(prompt, stderr) != EOF
        && fwrite(frame, 1, frame_len, stderr) == frame_len
        && fflush(stderr) == 0;
}

int ez_terminal_reply(const char *prompt, const unsigned char *frame, size_t frame_len,
                      char *reply, int capacity)
{
    if (ez_cancelled())
        return -1;
    int result = -1;
#ifdef _WIN32
    HANDLE input = GetStdHandle(STD_INPUT_HANDLE);
    DWORD previous;
    if (!GetConsoleMode(input, &previous))
        return -1;
    DWORD mode = (previous | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT) & ~ENABLE_ECHO_INPUT;
    if (!SetConsoleMode(input, mode))
        return -1;
    int announced = emit_request(prompt, frame, frame_len);
    wchar_t buffer[4098];
    int count = 0;
    const HANDLE handles[] = { cancellation, input };
    /* The helper supplies keyboard events to this private console. Waiting
     * on the cancellation event with the input avoids a Ctrl+C/read race. */
    while (announced && count < 4098 && WaitForMultipleObjects(2, handles, FALSE, INFINITE) == WAIT_OBJECT_0 + 1) {
        INPUT_RECORD record;
        DWORD received;
        if (!ReadConsoleInputW(input, &record, 1, &received) || received != 1)
            break;
        if (record.EventType != KEY_EVENT || !record.Event.KeyEvent.bKeyDown)
            continue;
        wchar_t character = record.Event.KeyEvent.uChar.UnicodeChar;
        if (character == L'\r' || character == L'\n') {
            result = count == 0 ? 0 : WideCharToMultiByte(
                CP_UTF8, WC_ERR_INVALID_CHARS, buffer, count, reply, capacity, NULL, NULL);
            if (count && result == 0)
                result = -1;
            break;
        }
        if (character != L'\0')
            buffer[count++] = character;
    }
    SecureZeroMemory(buffer, sizeof(buffer));
    if (!SetConsoleMode(input, previous))
        result = -1;
    fputc('\n', stderr);
    fflush(stderr);
#else
    struct termios previous;
    if (tcgetattr(STDIN_FILENO, &previous))
        return -1;
    struct termios mode = previous;
    mode.c_lflag &= ~(ECHO | ECHONL);
    if (tcsetattr(STDIN_FILENO, TCSANOW, &mode))
        return -1;
    int announced = emit_request(prompt, frame, frame_len);
    int count = 0;
    while (announced && !ez_cancelled() && count < capacity) {
        /* Use a bounded wait so cancellation between the flag check and
         * entering the syscall cannot strand the process at a prompt. */
        struct pollfd input = {STDIN_FILENO, POLLIN, 0};
        int ready = poll(&input, 1, 100);
        if (ready == 0 || (ready < 0 && errno == EINTR))
            continue;
        if (ready < 0 || read(STDIN_FILENO, reply + count, 1) != 1)
            break;
        if (reply[count] == '\n') {
            result = count;
            break;
        }
        ++count;
    }
    if (tcsetattr(STDIN_FILENO, TCSANOW, &previous))
        result = -1;
    fputc('\n', stderr);
    fflush(stderr);
#endif
    return ez_cancelled() ? -1 : result;
}
