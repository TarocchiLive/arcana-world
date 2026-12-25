#pragma once

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

typedef struct ArcanaHost ArcanaHost;
typedef struct {
    uint64_t id;
    const char *name; // 操作名是静态字符串，调用方无需释放。
} ArcanaCommand;

ArcanaHost *arcana_create(void);
int arcana_run(ArcanaHost *host);
bool arcana_next(const ArcanaHost *host, ArcanaCommand *command);
// version 仅在调用期间借用；空指针表示操作未接入。
bool arcana_reply(const ArcanaHost *host, uint64_t id, const char *version, size_t len);
void arcana_close(const ArcanaHost *host);
// 仅在窗口线程与队列工作协程都已退出后调用。
void arcana_destroy(ArcanaHost *host);
