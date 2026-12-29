#pragma once

#include <stdbool.h>
#include <stdint.h>

typedef struct ArcanaTray ArcanaTray;
enum {
    TRAY_STOPPED, TRAY_ENTER, TRAY_RESTORE, TRAY_QUIT,
    TRAY_AVAILABLE, TRAY_UNAVAILABLE
};

ArcanaTray *arcana_tray_create(void);
void arcana_tray_run(const ArcanaTray *, bool english);
void arcana_tray_set(const ArcanaTray *, int32_t live, bool lite, bool enabled);
void arcana_tray_probe(const ArcanaTray *);
int32_t arcana_tray_next(const ArcanaTray *);
void arcana_tray_stop(const ArcanaTray *);
// 事件循环和所有工作协程都退出后释放。
void arcana_tray_destroy(ArcanaTray *);
