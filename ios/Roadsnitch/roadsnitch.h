// C interface of crates/roadsnitch-ios, kept in step with its src/lib.rs by
// hand; its tests check every numbered value below against the Rust side.
//
// Ownership: every RsBytes / RsBytesList returned is the caller's and must be
// released once with its _free function. Input buffers are borrowed for the
// call; NULL with length 0 is an empty buffer. error_out parameters may be
// NULL; when set on failure they hold a UTF-8 description to free.
#ifndef ROADSNITCH_H
#define ROADSNITCH_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint8_t *ptr;
    size_t len;
} RsBytes;

typedef struct {
    RsBytes *items;
    size_t len;
} RsBytesList;

void roadsnitch_bytes_free(RsBytes bytes);
void roadsnitch_bytes_list_free(RsBytesList list);

// The Rust library's version; a static string the caller must not free.
const char *roadsnitch_version(void);

// GATT services and characteristics the app uses.
typedef enum {
    RS_UUID_SECURITY_SERVICE = 0,
    RS_UUID_SECURITY_CONTROL_POINT = 1,
    RS_UUID_SECURITY_DATA_SOURCE = 2,
    RS_UUID_SECURITY_STATUS = 3,
    RS_UUID_ASSIGNMENT_CONTROL = 4,
    RS_UUID_DISPLAY_CAPABILITY = 5,
    RS_UUID_DATA_CONTROL_POINT = 6,
    RS_UUID_FUNCTION_SOURCE = 7,
    RS_UUID_VEHICLE_SERVICE = 8,
} RsUuid;

// Writes the UUID's 16 big-endian bytes to out; false for an unknown which.
bool roadsnitch_uuid(uint32_t which, uint8_t out[16]);

// Security: pairing (key exchange) and validation of a saved session key.
typedef struct RsKeyExchange RsKeyExchange;
RsKeyExchange *roadsnitch_kx_new(RsBytes *error_out);
void roadsnitch_kx_free(RsKeyExchange *kx);
RsBytes roadsnitch_kx_request(const RsKeyExchange *kx);
bool roadsnitch_kx_session_key(const RsKeyExchange *kx, const uint8_t *response,
                               size_t response_len, uint8_t key_out[16],
                               RsBytes *error_out);
bool roadsnitch_is_secured(const uint8_t *status, size_t len);
RsBytes roadsnitch_validation_request(const uint8_t key[16]);
bool roadsnitch_validation_result(const uint8_t key[16], const uint8_t *reply,
                                  size_t reply_len, uint32_t *increment_out,
                                  RsBytes *error_out);

// Button assignments, in order; END goes after the last.
RsBytesList roadsnitch_assignment_writes(bool register_colors);
RsBytes roadsnitch_assignment_end(void);
// 1 accepted, 0 refused, -1 not an assignment result.
int32_t roadsnitch_assignment_result(const uint8_t *result, size_t len);

// The dash's function IDs, as FunctionNotificationSource reports them.
typedef enum {
    RS_FUNCTION_PREVIOUS = 1,
    RS_FUNCTION_NEXT = 2,
    RS_FUNCTION_BACK = 3,
    RS_FUNCTION_SELECT = 4,
    RS_FUNCTION_VOLUME_UP = 5,
    RS_FUNCTION_VOLUME_DOWN = 6,
    RS_FUNCTION_VOLUME_MUTE = 7,
    RS_FUNCTION_MENU = 8,
    RS_FUNCTION_MODE_APP = 9,
    RS_FUNCTION_MODE_DASH = 10,
} RsFunction;

// The function ID in a notification, or -1.
int32_t roadsnitch_function(const uint8_t *notification, size_t len);

// A command a press asks for.
typedef enum {
    RS_PRESS_VOLUME_UP = 0,
    RS_PRESS_VOLUME_DOWN = 1,
    RS_PRESS_TOGGLE_PLAY_PAUSE = 2,
    RS_PRESS_NEXT_TRACK = 3,
    // Turn the spoken directions off, or back on.
    RS_PRESS_TOGGLE_VOICE = 4,
    RS_PRESS_END_ROUTE = 5,
    // Play the playlist roadsnitch_screens_playlist names.
    RS_PRESS_PLAY_PLAYLIST = 6,
    RS_PRESS_PREVIOUS_TRACK = 7,
    // Start a route to the place roadsnitch_screens_place names.
    RS_PRESS_START_ROUTE = 8,
    // Fetch the weather and give it to roadsnitch_screens_set_weather.
    RS_PRESS_FETCH_WEATHER = 9,
} RsPress;

// One hour of weather.
typedef struct {
    // In the rider's unit, rounded.
    int16_t degrees;
    // Hours from now; 0 is now.
    uint8_t hours_ahead;
    // A WMO weather interpretation code, as Open-Meteo gives it.
    uint8_t code;
    // Not 0 by day.
    uint8_t day;
} RsWeatherHour;

// A route's next manoeuvre.
typedef enum {
    RS_MANEUVER_DEPART = 0,
    RS_MANEUVER_STRAIGHT = 1,
    RS_MANEUVER_MERGE = 2,
    RS_MANEUVER_FERRY = 3,
    RS_MANEUVER_TURN = 4,
    RS_MANEUVER_SLIGHT_TURN = 5,
    RS_MANEUVER_SHARP_TURN = 6,
    RS_MANEUVER_UTURN = 7,
    RS_MANEUVER_FORK = 8,
    RS_MANEUVER_RAMP = 9,
    RS_MANEUVER_ROUNDABOUT = 10,
    RS_MANEUVER_ROUNDABOUT_EXIT = 11,
    RS_MANEUVER_ARRIVE = 12,
} RsManeuver;

// Which way it goes; turns, forks, ramps and roundabouts need one.
typedef enum {
    RS_SIDE_NONE = 0,
    RS_SIDE_LEFT = 1,
    RS_SIDE_RIGHT = 2,
} RsSide;

// What the dash shows, kept by the app across connections: the page (music, the main menu, ...),
// the track for the music page and the route for the navigation page.
typedef struct RsScreens RsScreens;
RsScreens *roadsnitch_screens_new(void);
void roadsnitch_screens_free(RsScreens *screens);
// Each setter below that returns bool returns (or sets *redraw_out) whether
// the page the dash shows changed and must be sent again. The popup is apart
// from the page: ask roadsnitch_screens_popup_write after any of them.
bool roadsnitch_screens_set_track(RsScreens *screens, const char *app,
                                  const char *title, const char *artist,
                                  bool playing);
// The playlists the playlists page lists, by name, in order.
bool roadsnitch_screens_set_playlists(RsScreens *screens,
                                      const char *const *names, size_t count);
// The index in that list of the playlist the page shows or last had picked:
// read right after an RS_PRESS_PLAY_PLAYLIST, the playlist asked for.
size_t roadsnitch_screens_playlist(const RsScreens *screens);
// Where a route can be started to from the navigation page while none runs:
// the shortcuts, each a title ("Home") and its place's name, then the names
// of the favourite and of the recent places, each in order.
bool roadsnitch_screens_set_places(RsScreens *screens,
                                   const char *const *shortcut_titles,
                                   const char *const *shortcut_places,
                                   size_t shortcut_count,
                                   const char *const *favorites,
                                   size_t favorite_count,
                                   const char *const *recents,
                                   size_t recent_count);
// The index of the place an RS_PRESS_START_ROUTE asked for, in the shortcuts,
// then the favourites, then the recents, taken as one list.
size_t roadsnitch_screens_place(const RsScreens *screens);
// The weather an RS_PRESS_FETCH_WEATHER asked for: the place it is for (may
// be null), the unit, and the hours, soonest first. No hours: unavailable.
bool roadsnitch_screens_set_weather(RsScreens *screens, const char *place,
                                    bool fahrenheit,
                                    const RsWeatherHour *hours, size_t count);
// In place of the places while no route runs: a route to this place is being
// found.
bool roadsnitch_screens_set_finding(RsScreens *screens, const char *place);
// In place of the places while no route runs: two lines on why a route did
// not start. A null line1 takes this or the finding notice away.
bool roadsnitch_screens_set_problem(RsScreens *screens, const char *line1,
                                    const char *line2);
// Whether the directions are spoken, for the guidance screen's right button
// (on at first). With say, a popup says so until
// roadsnitch_screens_end_voice_notice. True if the page must be sent again.
bool roadsnitch_screens_set_voice(RsScreens *screens, bool on, bool say);
void roadsnitch_screens_end_voice_notice(RsScreens *screens);
// Whether the main menu offers navigation (it does at first). True if the page
// must be sent again.
bool roadsnitch_screens_set_navigation(RsScreens *screens, bool offered);
// Whether a near manoeuvre shows as a popup over the other pages (on at first).
void roadsnitch_screens_set_turn_popups(RsScreens *screens, bool on);
// The write that brings the dash's popup up to date, or empty if the last
// one written is the one wanted; ask after anything that changes the route,
// the page, the voice notice or the turn-popup switch.
RsBytes roadsnitch_screens_popup_write(RsScreens *screens);
// These leave the dash without a popup.
RsBytesList roadsnitch_screens_setup_writes(RsScreens *screens,
                                            uint8_t display_capability,
                                            bool switch_to_app);
RsBytes roadsnitch_screens_write(RsScreens *screens);
// The route's next manoeuvre (RsManeuver, RsSide, roundabout exit or 0), the
// metres to it, the road it leads onto, and the seconds and metres left to
// the destination (both 0 if unknown); false if the codes name none.
bool roadsnitch_screens_set_route(RsScreens *screens, int32_t kind,
                                  int32_t side, uint8_t exit,
                                  uint32_t distance_m, const char *road,
                                  uint32_t left_s, uint32_t left_m,
                                  bool *redraw_out);
bool roadsnitch_screens_clear_route(RsScreens *screens);
// A press on the current page: the RsPress to run, or -1; *redraw_out is set
// when the page changed and must be sent again (after running the command).
int32_t roadsnitch_screens_press(RsScreens *screens, int32_t function,
                                 bool *redraw_out);

// A screen-command receipt's request ID and status; false if not a receipt.
bool roadsnitch_receipt(const uint8_t *data, size_t len, uint8_t *id_out,
                        uint8_t *status_out);

#endif
