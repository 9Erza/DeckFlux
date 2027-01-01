// SPDX-License-Identifier: GPL-3.0-or-later
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <sddl.h>
#include <obs-module.h>
#include <obs-frontend-api.h>
#include <obs-audio-controls.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <map>
#include <string>
#include <thread>

OBS_DECLARE_MODULE()
OBS_MODULE_AUTHOR("DeckFlux")
const char *obs_module_name() { return "DeckFlux OBS Bridge"; }

namespace {
#ifdef BRIDGE_TEST
constexpr wchar_t endpoint[] = LR"(\\.\pipe\DeckFlux.OBS.test)";
#else
constexpr wchar_t endpoint[] = LR"(\\.\pipe\DeckFlux.OBS.v1)";
#endif
constexpr UINT dispatch = WM_APP + 1;
constexpr size_t limit = 65536;
HWND window;
HANDLE stop, done;
std::thread worker;
std::atomic_uint saved;
std::atomic_bool ready;

// One outstanding exchange. Only the UI thread touches OBS objects.
struct Request {
    char bytes[1034];
    DWORD size;
    ULONGLONG deadline;
};
Request request;
std::string response;
std::atomic_bool pending;

struct Meter {
    obs_volmeter_t *handle = obs_volmeter_create(OBS_FADER_LOG);
    std::atomic<float> peak{-INFINITY};
    bool seen = false;

    static void audio(void *ctx, const float *, const float *peaks, const float *)
    {
        auto &value = static_cast<Meter *>(ctx)->peak;
        float db = *std::max_element(peaks, peaks + MAX_AUDIO_CHANNELS);
        float old = value.load();
        while (db > old && !value.compare_exchange_weak(old, db)) {}
    }

    explicit Meter(obs_source_t *source)
    {
        if (handle && obs_volmeter_attach_source(handle, source))
            obs_volmeter_add_callback(handle, audio, this);
    }
    ~Meter()
    {
        if (handle) {
            obs_volmeter_remove_callback(handle, audio, this);
            obs_volmeter_destroy(handle);
        }
    }
};
std::map<std::string, Meter> meters;

struct Snapshot {
    std::string data = "DF1";
    bool levels;
    bool full = false;

    template<class T> void put(T value)
    {
        if (data.size() + sizeof value > limit) full = true;
        else data.append(reinterpret_cast<const char *>(&value), sizeof value);
    }
    void name(const char *s)
    {
        size_t n = s ? strlen(s) : 0;
        if (n > 1024 || data.size() + n + 2 > limit) { full = true; return; }
        put(uint16_t(n));
        if (n) data.append(s, n);
    }
    static bool input(void *ctx, obs_source_t *source)
    {
        auto &out = *static_cast<Snapshot *>(ctx);
        if (obs_source_removed(source)) return true;
        out.put('I');
        out.name(obs_source_get_name(source));
        out.name(obs_source_get_id(source));
        out.put(uint8_t(obs_source_muted(source)));
        out.put(obs_source_get_volume(source));
        float peak = 0;
        if (out.levels && (obs_source_get_output_flags(source) & OBS_SOURCE_AUDIO)) {
            auto &meter = meters.try_emplace(obs_source_get_uuid(source), source).first->second;
            meter.seen = true;
            peak = std::pow(10.f, meter.peak.exchange(-INFINITY) / 20.f);
        }
        out.put(peak);
        return !out.full;
    }
    static bool item(obs_scene_t *, obs_sceneitem_t *entry, void *ctx)
    {
        auto &out = *static_cast<Snapshot *>(ctx);
        out.put('V');
        out.name(obs_source_get_name(obs_sceneitem_get_source(entry)));
        out.put(uint8_t(obs_sceneitem_visible(entry)));
        return !out.full;
    }
    void time(obs_output_t *output)
    {
        auto video = output ? obs_output_video(output) : nullptr;
        double fps = video ? video_output_get_frame_rate(video) : 0;
        int frames = output ? std::max(0, obs_output_get_total_frames(output)) : 0;
        put(uint64_t(fps > 0 ? 1000.0 * frames / fps : 0));
        put(uint32_t(frames));
        put(uint32_t(output ? std::max(0, obs_output_get_frames_dropped(output)) : 0));
        if (output) obs_output_release(output);
    }
    std::string read(bool accepted, unsigned baseline)
    {
        put(uint8_t(accepted));
        put(baseline);
        put(saved.load());
        bool record = obs_frontend_recording_active();
        bool stream = obs_frontend_streaming_active();
        put(uint8_t(int(record) | (obs_frontend_recording_paused() << 1) | (stream << 2) |
                    (obs_frontend_replay_buffer_active() << 3) | (obs_frontend_virtualcam_active() << 4) |
                    (obs_frontend_preview_program_mode_active() << 5)));
        time(record ? obs_frontend_get_recording_output() : nullptr);
        time(stream ? obs_frontend_get_streaming_output() : nullptr);
        auto current = obs_frontend_get_current_scene();
        name(current ? obs_source_get_name(current) : nullptr);
        if (current) {
            if (auto scene = obs_scene_from_source(current))
                obs_scene_enum_items(scene, item, this);
            obs_source_release(current);
        }
        auto scenes = obs_frontend_get_scene_names();
        if (scenes) {
            for (auto p = scenes; *p && !full; ++p) { put('S'); name(*p); }
            bfree(scenes);
        }
        for (auto &[id, meter] : meters) meter.seen = false;
        obs_enum_sources(input, this);
        std::erase_if(meters, [](auto &pair) { return !pair.second.seen; });
        return full ? std::string{} : std::move(data);
    }
};

bool execute(char op, const char *name, float volume)
{
    switch (op) {
    case '?': return true;
    case 'R':
        if (obs_frontend_recording_active()) obs_frontend_recording_stop();
        else obs_frontend_recording_start();
        return true;
    case 'P':
        if (!obs_frontend_recording_active()) return false;
        obs_frontend_recording_pause(!obs_frontend_recording_paused());
        return true;
    case 'L':
        if (obs_frontend_streaming_active()) obs_frontend_streaming_stop();
        else obs_frontend_streaming_start();
        return true;
    case 'C':
#ifndef BRIDGE_TEST
        if (auto output = obs_frontend_get_virtualcam_output()) obs_output_release(output);
        else return false;
#endif
        if (obs_frontend_virtualcam_active()) obs_frontend_stop_virtualcam();
        else obs_frontend_start_virtualcam();
        return true;
    case 'T':
        if (!obs_frontend_preview_program_mode_active()) return false;
        obs_frontend_preview_program_trigger_transition();
        return true;
    case 'B':
#ifndef BRIDGE_TEST
        if (auto output = obs_frontend_get_replay_buffer_output()) obs_output_release(output);
        else return false;
#endif
        if (obs_frontend_replay_buffer_active()) obs_frontend_replay_buffer_stop();
        else obs_frontend_replay_buffer_start();
        return true;
    case 'F':
        if (!obs_frontend_replay_buffer_active()) return false;
        obs_frontend_replay_buffer_save();
        return true;
    case 'V': {
        auto current = obs_frontend_get_current_scene();
        if (!current) return false;
        auto scene = obs_scene_from_source(current);
        auto item = scene ? obs_scene_find_source(scene, name) : nullptr;
        bool ok = item && obs_sceneitem_set_visible(item, !obs_sceneitem_visible(item));
        obs_source_release(current);
        return ok;
    }
    case 'S': case 'M': case 'A': {
        auto source = obs_get_source_by_name(name);
        if (!source) return false;
        bool ok = true;
        if (op == 'S' && obs_source_is_scene(source)) obs_frontend_set_current_scene(source);
        else if (op == 'M') obs_source_set_muted(source, !obs_source_muted(source));
        else if (op == 'A') obs_source_set_volume(source, volume);
        else ok = false;
        obs_source_release(source);
        return ok;
    }
    default: return false;
    }
}

LRESULT CALLBACK process(HWND hwnd, UINT msg, WPARAM w, LPARAM l)
{
    if (msg != dispatch) return DefWindowProcW(hwnd, msg, w, l);
    if (!pending.exchange(false)) return 0;
    response.clear();
    try {
        if (!ready || GetTickCount64() > request.deadline || !request.size) {
            meters.clear();
        } else {
            auto p = request.bytes;
            float volume;
            memcpy(&volume, p + 5, 4);
            unsigned baseline = saved.load();
            bool accepted = execute(p[3], p + 9, volume);
            Snapshot snapshot;
            snapshot.levels = p[4] != 0;
            response = snapshot.read(accepted, baseline);
        }
    } catch (...) { response.clear(); }
    SetEvent(done);
    return 0;
}

bool valid()
{
    auto p = request.bytes;
    auto n = request.size;
    if (n < 9 || n > sizeof request.bytes - 1 || memcmp(p, "DF1", 3) ||
        !p[3] || !strchr("?RPLCTBFVSMA", p[3]) || uint8_t(p[4]) > 1) return false;
    float volume;
    memcpy(&volume, p + 5, 4);
    if (!(volume >= 0 && volume <= 1) || (p[3] != 'A' && volume != 0)) return false;
    p[n] = 0;
    if (!strchr("VSMA", p[3])) return n == 9;
    return n > 9 && !memchr(p + 9, 0, n - 9) &&
           MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, p + 9, int(n - 9), nullptr, 0);
}

bool submit()
{
    request.deadline = GetTickCount64() + 500;
    pending = true;
    if (!PostMessageW(window, dispatch, 0, 0)) { pending = false; return false; }
    HANDLE events[]{stop, done};
    return WaitForMultipleObjects(2, events, FALSE, INFINITE) == WAIT_OBJECT_0 + 1;
}

void serve(HANDLE pipe)
{
    while (WaitForSingleObject(stop, 0) == WAIT_TIMEOUT) {
        // In nonblocking mode TRUE means listening, not connected.
        DWORD status = ConnectNamedPipe(pipe, nullptr) ? ERROR_PIPE_LISTENING : GetLastError();
        if (status != ERROR_PIPE_CONNECTED) {
            if (status == ERROR_NO_DATA) DisconnectNamedPipe(pipe);
            WaitForSingleObject(stop, 50);
            continue;
        }
        auto last = GetTickCount64();
        while (WaitForSingleObject(stop, 0) == WAIT_TIMEOUT) {
            if (!ReadFile(pipe, request.bytes, sizeof request.bytes, &request.size, nullptr)) {
                if (GetLastError() != ERROR_NO_DATA || GetTickCount64() - last > 2000) break;
                WaitForSingleObject(stop, 5);
                continue;
            }
            if (!valid() || !submit() || response.empty()) break;
            DWORD written;
            if (!WriteFile(pipe, response.data(), DWORD(response.size()), &written, nullptr) ||
                written != response.size()) break;
            last = GetTickCount64();
        }
        DisconnectNamedPipe(pipe);
        request.size = 0;
        if (!submit()) break;
    }
    CloseHandle(pipe);
}

HANDLE create_pipe()
{
    alignas(TOKEN_USER) BYTE buffer[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE];
    DWORD bytes;
    if (!GetTokenInformation(GetCurrentProcessToken(), TokenUser, buffer, sizeof buffer, &bytes))
        return INVALID_HANDLE_VALUE;
    LPWSTR sid;
    if (!ConvertSidToStringSidW(reinterpret_cast<TOKEN_USER *>(buffer)->User.Sid, &sid))
        return INVALID_HANDLE_VALUE;
    wchar_t acl[512];
    swprintf_s(acl, L"O:%sD:P(A;;GA;;;%s)", sid, sid);
    LocalFree(sid);
    SECURITY_ATTRIBUTES sa{sizeof sa, nullptr, FALSE};
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(acl, SDDL_REVISION_1, &sa.lpSecurityDescriptor, nullptr))
        return INVALID_HANDLE_VALUE;
    auto pipe = CreateNamedPipeW(endpoint, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
        PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
        1, limit, 4096, 0, &sa);
    LocalFree(sa.lpSecurityDescriptor);
    return pipe;
}

void event(obs_frontend_event type, void *)
{
    if (type == OBS_FRONTEND_EVENT_FINISHED_LOADING) ready = true;
    if (type == OBS_FRONTEND_EVENT_REPLAY_BUFFER_SAVED) ++saved;
    if (type == OBS_FRONTEND_EVENT_EXIT || type == OBS_FRONTEND_EVENT_SCRIPTING_SHUTDOWN) {
        ready = false;
        SetEvent(stop);
        meters.clear();
    }
}
} // namespace

bool obs_module_load()
{
    if (obs_get_version() < LIBOBS_API_VER) return false;
    auto pipe = create_pipe();
    if (pipe == INVALID_HANDLE_VALUE) return false;
    WNDCLASSW cls{};
    cls.hInstance = GetModuleHandleW(nullptr);
    cls.lpfnWndProc = process;
    cls.lpszClassName = L"DeckFluxObsDispatch";
    if (RegisterClassW(&cls)) {
        window = CreateWindowExW(0, cls.lpszClassName, nullptr, 0, 0, 0, 0, 0,
                                  HWND_MESSAGE, nullptr, cls.hInstance, nullptr);
        stop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        done = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        if (window && stop && done) {
            pending = false;
            try {
                worker = std::thread(serve, pipe);
                obs_frontend_add_event_callback(event, nullptr);
                return true;
            } catch (...) {}
        }
        if (window) DestroyWindow(window);
        if (stop) CloseHandle(stop);
        if (done) CloseHandle(done);
        UnregisterClassW(cls.lpszClassName, cls.hInstance);
    }
    CloseHandle(pipe);
    return false;
}

void obs_module_unload()
{
    ready = false;
    SetEvent(stop);
    worker.join();
    obs_frontend_remove_event_callback(event, nullptr);
    meters.clear();
    DestroyWindow(window);
    UnregisterClassW(L"DeckFluxObsDispatch", GetModuleHandleW(nullptr));
    CloseHandle(stop);
    CloseHandle(done);
}
