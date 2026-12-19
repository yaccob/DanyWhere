// What the input method needs from macOS's input sources (Text Input
// Sources), behind a protocol so the core can be tested with a fake.

#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

@protocol DWSystem <NSObject>
/// TISInputSourceID of the current keyboard input source.
- (nullable NSString *)currentInputSourceID;
/// TISSelectInputSource on the source with that id.
- (BOOL)selectInputSourceWithID:(NSString *)sourceID reason:(NSString *_Nullable *_Nullable)reason;
/// TISSetInputMethodKeyboardLayoutOverride with the keyboard layout of that
/// id; nil sets the most recently used ASCII-capable layout, which is what
/// macOS uses without an override.
- (BOOL)setKeyboardLayoutOverrideWithID:(nullable NSString *)sourceID reason:(NSString *_Nullable *_Nullable)reason;
/// Bundle id of the application in front (NSWorkspace's
/// frontmostApplication); nil when it can't be told.
- (nullable NSString *)frontmostApplicationID;
/// The application the process of a text field of `bundleID` works for:
/// `bundleID` for a regular application; for a process that is no regular
/// application, the regular application responsible for it (a sandboxed
/// application's save panel, a pane of System Settings), or "" where it
/// works for nobody but itself (Spotlight, Raycast, Alfred). nil where it
/// can't be told.
- (nullable NSString *)applicationOfFieldIn:(NSString *)bundleID;
@end

/// The real one, on Text Input Sources and NSWorkspace. Main thread only.
@interface DWSystemTIS : NSObject <DWSystem>
@end

NS_ASSUME_NONNULL_END
