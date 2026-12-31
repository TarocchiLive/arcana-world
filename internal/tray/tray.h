#pragma once

#include <stdbool.h>
#include <stdint.h>

typedef struct ArcanaTray ArcanaTray;
enum {
    TRAY_STOPPED, TRAY_ENTER, TRAY_RESTORE, TRAY_QUIT,
    TRAY_AVAILABLE, TRAY_UNAVAILABLE,
    TRAY_TOGGLE_OVERLAY, TRAY_TOGGLE_VOICE, TRAY_SILENCE, TRAY_CONNECT_OBS
};
enum { TRAY_LIVE_UNKNOWN, TRAY_OFF_AIR, TRAY_LIVE };

typedef struct {
    int64_t room;       // 0 表示尚未载入
    int32_t live;
    bool lite;
    bool switchable;    // 可以进入轻量模式或恢复窗口
    bool ready;         // 可以执行业务命令
    bool obs;
    bool overlay, overlay_locked;
    bool voice, voice_locked;
} ArcanaTrayMenu;

ArcanaTray *arcana_tray_create(void);
void arcana_tray_run(const ArcanaTray *, bool english);
void arcana_tray_set(const ArcanaTray *, ArcanaTrayMenu menu);
void arcana_tray_probe(const ArcanaTray *);
int32_t arcana_tray_next(const ArcanaTray *);
void arcana_tray_stop(const ArcanaTray *);
// 事件循环和所有工作协程都退出后释放。
void arcana_tray_destroy(ArcanaTray *);
