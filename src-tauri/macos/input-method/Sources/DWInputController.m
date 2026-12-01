#import "DWInputController.h"

#import "DWLog.h"

@implementation DanyWhereInputController

- (void)activateServer:(id)sender {
    [super activateServer:sender];
    [DWCore.shared clientActivated:self];
}

- (void)deactivateServer:(id)sender {
    [DWCore.shared clientDeactivated:self];
    [super deactivateServer:sender];
}

- (void)inputControllerWillClose {
    [DWCore.shared clientClosed:self];
    [super inputControllerWillClose];
}

- (NSUInteger)recognizedEvents:(id)sender {
    return NSEventMaskKeyDown;
}

/// NO lets the key through to the app unchanged; only a key caught for
/// stage 2 can make this return YES (swallowed).
- (BOOL)handleEvent:(NSEvent *)event client:(id)sender {
    if (event.type != NSEventTypeKeyDown) return NO;
    DWCore *core = DWCore.shared;
    if (!core) return NO;
    return [core handleKeyDownWithCode:event.keyCode
                         modifierFlags:event.modifierFlags
                              isRepeat:event.isARepeat
                                client:self];
}

#pragma mark - DWTextClient

- (NSString *)clientBundleID {
    id<IMKTextInput> client = [self client];
    if (!client) return nil;
    @try {
        return [client bundleIdentifier];
    } @catch (NSException *exception) {
        return nil;
    }
}

- (DWSelection *)readSelection {
    id<IMKTextInput> client = [self client];
    if (!client) return nil;
    @try {
        NSRange range = [client selectedRange];
        if (range.location == NSNotFound || range.length == 0) {
            return [[DWSelection alloc] initWithRange:range text:nil via:nil];
        }
        NSAttributedString *attributed = [client attributedSubstringFromRange:range];
        if (attributed.length > 0) {
            return [[DWSelection alloc] initWithRange:range text:attributed.string via:@"attributed"];
        }
        NSRange actual = NSMakeRange(NSNotFound, 0);
        NSString *string = [client stringFromRange:range actualRange:&actual];
        if (string.length > 0) {
            return [[DWSelection alloc] initWithRange:range text:string via:@"string"];
        }
        return [[DWSelection alloc] initWithRange:range text:nil via:nil];
    } @catch (NSException *exception) {
        DWLogEvent(@"selection raised %@", exception.name);
        return nil;
    }
}

- (NSString *)insertText:(NSString *)text afterSelection:(BOOL)after {
    id<IMKTextInput> client = [self client];
    if (!client) return DWReasonNoClient;
    @try {
        NSRange replacement = NSMakeRange(NSNotFound, 0);
        if (after) {
            NSRange selected = [client selectedRange];
            replacement = DWReplacementRangeAfterSelection(selected);
            if (replacement.location == NSNotFound) {
                DWLogEvent(@"insert: at the cursor (no selection to keep)");
            } else {
                DWLogEvent(@"insert: after the selection {%lu, %lu}", (unsigned long)selected.location,
                           (unsigned long)selected.length);
            }
        }
        [client insertText:text replacementRange:replacement];
    } @catch (NSException *exception) {
        DWLogEvent(@"insertText raised %@", exception.name);
        return DWReasonError;
    }
    return nil;
}

@end
