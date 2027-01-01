// Headless frontend stand-in. No actual output or device is opened.
#include <obs-frontend-api.h>

static obs_frontend_event_cb notify;
static bool replay, saved;
void obs_frontend_add_event_callback(obs_frontend_event_cb cb, void *)
{
    notify = cb;
    notify(OBS_FRONTEND_EVENT_FINISHED_LOADING, nullptr);
}
void obs_frontend_remove_event_callback(obs_frontend_event_cb, void *) { notify = nullptr; }
bool obs_frontend_recording_active() { return false; }
bool obs_frontend_recording_paused() { return false; }
bool obs_frontend_streaming_active() { return false; }
bool obs_frontend_preview_program_mode_active() { return false; }
bool obs_frontend_virtualcam_active() { return false; }
bool obs_frontend_replay_buffer_active() { return replay; }
void obs_frontend_replay_buffer_start() { replay = true; }
void obs_frontend_replay_buffer_stop() { replay = false; }
void obs_frontend_replay_buffer_save()
{
    if (!saved) notify(OBS_FRONTEND_EVENT_REPLAY_BUFFER_SAVED, nullptr);
    saved = true; // Drop the second event to test timeouts.
}
obs_output_t *obs_frontend_get_recording_output() { return nullptr; }
obs_output_t *obs_frontend_get_streaming_output() { return nullptr; }
obs_source_t *obs_frontend_get_current_scene() { return nullptr; }
char **obs_frontend_get_scene_names() { return nullptr; }
void obs_frontend_set_current_scene(obs_source_t *) {}
void obs_frontend_recording_pause(bool) {}
void obs_frontend_recording_start() {}
void obs_frontend_recording_stop() {}
void obs_frontend_streaming_start() {}
void obs_frontend_streaming_stop() {}
void obs_frontend_start_virtualcam() {}
void obs_frontend_stop_virtualcam() {}
void obs_frontend_preview_program_trigger_transition() {}
