#import "DWSystem.h"

#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <dlfcn.h>

/// The process macOS holds responsible for `pid` (the application that
/// launched an XPC service or an extension); 0 where it can't be told.
/// libsystem's `responsibility_get_pid_responsible_for_pid` has no header,
/// so it is looked up, and its absence tells nothing.
static pid_t ResponsibleFor(pid_t pid) {
    typedef pid_t (*Lookup)(pid_t);
    static Lookup lookup;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        lookup = (Lookup)dlsym(RTLD_DEFAULT, "responsibility_get_pid_responsible_for_pid");
    });
    if (!lookup) return 0;
    pid_t responsible = lookup(pid);
    return responsible > 0 ? responsible : 0;
}

/// The input source with that id: enabled ones first, then every installed
/// one (a keyboard layout override need not be enabled).
static TISInputSourceRef CopySource(NSString *sourceID) {
    NSDictionary *properties = @{(__bridge NSString *)kTISPropertyInputSourceID: sourceID};
    for (int includeAll = 0; includeAll <= 1; includeAll++) {
        CFArrayRef list = TISCreateInputSourceList((__bridge CFDictionaryRef)properties, includeAll ? true : false);
        if (!list) continue;
        TISInputSourceRef source = NULL;
        if (CFArrayGetCount(list) > 0) {
            source = (TISInputSourceRef)CFRetain(CFArrayGetValueAtIndex(list, 0));
        }
        CFRelease(list);
        if (source) return source;
    }
    return NULL;
}

@implementation DWSystemTIS

- (NSString *)currentInputSourceID {
    TISInputSourceRef current = TISCopyCurrentKeyboardInputSource();
    if (!current) return nil;
    NSString *sourceID = (__bridge NSString *)TISGetInputSourceProperty(current, kTISPropertyInputSourceID);
    NSString *copy = [sourceID copy];
    CFRelease(current);
    return copy;
}

- (BOOL)selectInputSourceWithID:(NSString *)sourceID reason:(NSString **)reason {
    TISInputSourceRef source = CopySource(sourceID);
    if (!source) {
        if (reason) *reason = @"no such input source";
        return NO;
    }
    OSStatus status = TISSelectInputSource(source);
    CFRelease(source);
    if (status != noErr) {
        if (reason) *reason = [NSString stringWithFormat:@"TISSelectInputSource: %d", (int)status];
        return NO;
    }
    return YES;
}

- (BOOL)setKeyboardLayoutOverrideWithID:(NSString *)sourceID reason:(NSString **)reason {
    TISInputSourceRef layout = sourceID ? CopySource(sourceID) : TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
    if (!layout) {
        if (reason) *reason = @"no such keyboard layout";
        return NO;
    }
    OSStatus status = TISSetInputMethodKeyboardLayoutOverride(layout);
    CFRelease(layout);
    if (status != noErr) {
        if (reason) *reason = [NSString stringWithFormat:@"TISSetInputMethodKeyboardLayoutOverride: %d", (int)status];
        return NO;
    }
    return YES;
}

- (NSString *)frontmostApplicationID {
    return [NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier copy];
}

/// The application the process `app` works for (`applicationsOfFieldIn:`);
/// nil where it can't be told.
static NSString *_Nullable ApplicationOf(NSRunningApplication *app, NSString *bundleID) {
    if (app.activationPolicy == NSApplicationActivationPolicyRegular) return bundleID;
    pid_t pid = app.processIdentifier;
    pid_t responsible = ResponsibleFor(pid);
    if (responsible == 0) return nil;
    if (responsible == pid) return @"";
    NSRunningApplication *host = [NSRunningApplication runningApplicationWithProcessIdentifier:responsible];
    if (!host) return nil;
    if (host.activationPolicy != NSApplicationActivationPolicyRegular) return @"";
    return host.bundleIdentifier.length > 0 ? [host.bundleIdentifier copy] : nil;
}

- (NSSet<NSString *> *)applicationsOfFieldIn:(NSString *)bundleID {
    if (bundleID.length == 0) return nil;
    NSMutableSet<NSString *> *owners = [NSMutableSet set];
    for (NSRunningApplication *app in [NSRunningApplication runningApplicationsWithBundleIdentifier:bundleID]) {
        NSString *owner = ApplicationOf(app, bundleID);
        if (owner) [owners addObject:owner];
    }
    return owners.count > 0 ? owners : nil;
}

@end
