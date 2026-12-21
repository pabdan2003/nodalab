// SPDX-License-Identifier: MIT
#import <Foundation/Foundation.h>

void *nodalab_objc_boundary(void *state, void (*invoke)(void *)) {
    @try {
        invoke(state);
        return NULL;
    } @catch (id exception) {
        // The caller adopts this reference in an owning Objective-C pointer.
        return (__bridge_retained void *)exception;
    }
}
