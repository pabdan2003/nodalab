// SPDX-License-Identifier: MIT
#include <dispatch/dispatch.h>
#include <pthread.h>
void nodalab_main_sync(void *ctx, void (*invoke)(void *)) {
    if (pthread_main_np()) invoke(ctx);
    else dispatch_sync_f(dispatch_get_main_queue(), ctx, invoke);
}
