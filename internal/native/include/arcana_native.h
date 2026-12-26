#pragma once

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

typedef struct ArcanaHost ArcanaHost;
typedef struct {
    const uint8_t *data;
    size_t len;
} ArcanaFrame;

ArcanaHost *arcana_create(void);
int arcana_run(ArcanaHost *host, bool english);
// 单消费者：请求由 Rust 分配，Go 解码后调用 arcana_release 归还一次。
bool arcana_next(const ArcanaHost *host, ArcanaFrame *frame);
void arcana_release(ArcanaFrame frame);
// 回执由 Go 持有，Rust 在调用返回前完成解码。
bool arcana_reply(const ArcanaHost *host, const uint8_t *data, size_t len);
void arcana_close(const ArcanaHost *host);
// 仅在窗口线程与队列工作协程都已退出后调用。
void arcana_destroy(ArcanaHost *host);
