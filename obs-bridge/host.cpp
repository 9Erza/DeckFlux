// Exercise a real libobs module, synthetic source and audio path without OBS Studio's GUI.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <obs.h>
#include <util/platform.h>
#include <cassert>
#include <cstdio>

int main()
{
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    // Like OBS Studio, have the frontend loaded before opening third-party modules.
    auto frontend = LoadLibraryW(L"bin/64bit/obs-frontend-api.dll");
    assert(frontend);
    assert(obs_startup("en-US", nullptr, nullptr));
    obs_audio_info info{48000, SPEAKERS_STEREO};
    assert(obs_reset_audio(&info));
    obs_source_info input{};
    input.id = "synthetic";
    input.type = OBS_SOURCE_TYPE_INPUT;
    input.output_flags = OBS_SOURCE_AUDIO;
    input.get_name = [](void *) { return "Test"; };
    input.create = [](obs_data_t *, obs_source_t *s) -> void * { return s; };
    input.destroy = [](void *) {};
    obs_register_source(&input);
    auto source = obs_source_create("synthetic", "Test", nullptr, nullptr);
    assert(source);
    obs_module_t *module = nullptr;
    // Resolve the production DLL against the actual frontend ABI without
    // starting its production endpoint. Initialize only the isolated module.
    assert(obs_open_module(&module, "./deckflux-obs.dll", ".") == MODULE_SUCCESS);
    assert(strcmp(obs_get_module_name(module), "DeckFlux OBS Bridge") == 0);
    assert(obs_open_module(&module, "./test.dll", ".") == MODULE_SUCCESS);
    assert(obs_init_module(module));
    float samples[480]{};
    samples[100] = 0.25f;
    obs_source_audio audio{};
    audio.data[0] = audio.data[1] = reinterpret_cast<uint8_t *>(samples);
    audio.frames = 480;
    audio.speakers = SPEAKERS_STEREO;
    audio.format = AUDIO_FORMAT_FLOAT_PLANAR;
    audio.samples_per_sec = 48000;
    auto start = GetTickCount64();
    DWORD available;
    while (GetTickCount64() - start < 90000 &&
           PeekNamedPipe(GetStdHandle(STD_INPUT_HANDLE), nullptr, 0, nullptr, &available, nullptr) && !available) {
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        audio.timestamp = os_gettime_ns();
        obs_source_output_audio(source, &audio);
        MsgWaitForMultipleObjects(0, nullptr, FALSE, 10, QS_ALLINPUT);
    }
    obs_source_release(source);
    obs_shutdown();
    FreeLibrary(frontend);
    return 0;
}
