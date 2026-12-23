#import "DWCore.h"

#import "DWLog.h"

/// While its source is selected and not connected, the input method tries
/// to connect this often (PROTOCOL.md, "The link").
static const NSTimeInterval kReconnectInterval = 2.0;

static DWCore *gShared;

static NSString *Shown(NSString *bundleID) {
    return bundleID.length > 0 ? bundleID : @"?";
}

/// How long a text is and how many line breaks it holds, for the log; never
/// the text.
static NSString *Measured(NSString *text) {
    NSUInteger breaks = 0;
    for (NSUInteger i = 0; i < text.length; i++) {
        if ([text characterAtIndex:i] == '\n') breaks++;
    }
    return [NSString stringWithFormat:@"%lu characters, %lu line break(s)", (unsigned long)text.length,
                                      (unsigned long)breaks];
}

static double MillisecondsSince(CFAbsoluteTime start) {
    return (CFAbsoluteTimeGetCurrent() - start) * 1000.0;
}

/// How long after a held key went through a press of the same key counts as
/// the key coming once more, for the log.
static const double kOnceMoreMs = 1000.0;

/// A wall-clock time with milliseconds, local, as the log's lines have it.
static NSString *ClockTime(void) {
    static NSDateFormatter *formatter;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        formatter = [[NSDateFormatter alloc] init];
        formatter.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
        formatter.dateFormat = @"HH:mm:ss.SSS";
    });
    return [formatter stringFromDate:[NSDate date]];
}

@implementation DWCore {
    id<DWSystem> _system;
    NSTimer *_timer;
    /// An `insert` that came while no text field had the input method; it
    /// goes into the next activated field, or answers `no_client` after
    /// `clientWait`.
    DWIncoming *_pendingInsert;
    uint64_t _pendingGeneration;
    /// The application `active` named for the current field, which its
    /// `inactive` names again (a closed client may no longer say it).
    NSString *_currentBundleID;
    /// The fields activated and not yet deactivated or closed, in the
    /// order of their activation.
    NSMutableArray<id<DWTextClient>> *_fields;
    /// The catch whose key went through last, its key and when, so that the
    /// log tells a press of it that comes once more right after.
    long long _wentThroughID;
    uint16_t _wentThroughCode;
    CFAbsoluteTime _wentThroughAt;
}

+ (DWCore *)shared {
    @synchronized(self) {
        return gShared;
    }
}

+ (void)setShared:(DWCore *)shared {
    @synchronized(self) {
        gShared = shared;
    }
}

- (instancetype)initWithInputSourceID:(NSString *)inputSourceID link:(DWLink *)link system:(id<DWSystem>)system {
    if ((self = [super init])) {
        _inputSourceID = [inputSourceID copy];
        _link = link;
        _system = system;
        _catchState = [[DWCatchState alloc] init];
        _holdGate = [[DWHoldGate alloc] init];
        _clientWait = 0.5;
        _fields = [NSMutableArray array];
        _quitHandler = ^{
            [[DWLog shared] flush];
            exit(0);
        };
        link.delegate = self;
    }
    return self;
}

- (void)start {
    [_link connect];
    _timer = [NSTimer timerWithTimeInterval:kReconnectInterval
                                     target:self
                                   selector:@selector(timerFired:)
                                   userInfo:nil
                                    repeats:YES];
    _timer.tolerance = 0.5;
    [[NSRunLoop mainRunLoop] addTimer:_timer forMode:NSRunLoopCommonModes];
}

- (void)timerFired:(NSTimer *)timer {
    [self tick];
}

- (void)tick {
    if (_link.connected) return;
    if ([[_system currentInputSourceID] isEqualToString:_inputSourceID]) [_link connect];
}

#pragma mark - Text fields

/// `bundleID`, the application in front and the selected source, for the
/// log: what tells apart why a field lost the input method.
- (NSString *)describedField:(NSString *)bundleID {
    return [NSString stringWithFormat:@"%@ (front %@, source %@)", Shown(bundleID),
                                      Shown([_system frontmostApplicationID]), Shown([_system currentInputSourceID])];
}

/// The window level above which a field floats over the ordinary windows
/// (NSNormalWindowLevel).
static const NSInteger kOrdinaryWindowLevel = 0;

/// Whether `client`, a field of `bundleID`, is one the person can type into
/// while `front` is the application in front: the application in front's
/// own; a panel that floats above the ordinary windows and takes the keys
/// without bringing its application to the front (a launcher on a shortcut,
/// a password manager's quick access), whoever it works for; a panel that
/// works for nobody but itself (Spotlight, Raycast, Alfred); or a process
/// that works for the application in front (a sandboxed application's save
/// panel: of a service that runs once per application, one of its processes
/// does). Never an ordinary window that works only for applications behind
/// (a pane of System Settings open behind), nor one whose process can't be
/// told.
- (BOOL)field:(id<DWTextClient>)client of:(NSString *)bundleID typedIntoWith:(NSString *)front {
    if ([bundleID isEqualToString:front]) return YES;
    if (bundleID.length == 0) return NO;
    if (client.windowLevel > kOrdinaryWindowLevel) return YES;
    NSSet<NSString *> *owners = [_system applicationsOfFieldIn:bundleID];
    return [owners containsObject:@""] || [owners containsObject:front];
}

/// The field the input method has: of the fields activated and not yet
/// deactivated, the one activated last that the person can type into
/// ([field:of:typedIntoWith:]). A field that works for an application
/// behind is never it (test stand, 2026-12-19: the Keyboard pane of System
/// Settings, open behind TextEdit, was activated in the same instant as
/// TextEdit's field, and took the dictation), and a panel in front of the
/// application (Spotlight over TextEdit) is, though TextEdit's field may
/// still be activated behind it. Where the application in front can't be
/// told, the one activated last.
- (nullable id<DWTextClient>)fieldOfTheFront {
    NSString *front = [_system frontmostApplicationID];
    for (id<DWTextClient> client in _fields.reverseObjectEnumerator) {
        if (front.length == 0 || [self field:client of:client.clientBundleID ?: @"" typedIntoWith:front]) return client;
    }
    return nil;
}

/// Makes the field of the application in front the current one, and tells
/// the app where that changed: `active` for a new one, `inactive` naming
/// what the last `active` named where none is left. An `insert` waiting for
/// a field goes into a new one.
- (void)settleField {
    id<DWTextClient> field = [self fieldOfTheFront];
    if (field == _currentClient) return;
    if (!field) {
        NSString *bundleID = _currentBundleID ?: @"";
        _currentClient = nil;
        _currentBundleID = nil;
        [_link send:[DWOutgoing inactiveWithClient:bundleID]];
        return;
    }
    _currentClient = field;
    NSString *bundleID = field.clientBundleID ?: @"";
    _currentBundleID = bundleID;
    [_link send:[DWOutgoing activeWithClient:bundleID]];
    if (_layoutSource) [self applyLayout];
    DWIncoming *pending = _pendingInsert;
    if (pending) {
        _pendingInsert = nil;
        [self handleInsert:pending];
    }
}

- (void)clientActivated:(id<DWTextClient>)client {
    NSString *bundleID = client.clientBundleID ?: @"";
    DWLogEvent(@"activate: %@", [self describedField:bundleID]);
    [_fields removeObjectIdenticalTo:client];
    [_fields addObject:client];
    if (client == _currentClient) {
        // The same field again: told again, as each activate was.
        [_link send:[DWOutgoing activeWithClient:bundleID]];
        if (_layoutSource) [self applyLayout];
    } else {
        if ([self fieldOfTheFront] != client) {
            DWLogEvent(@"activate: %@ isn't the application in front (works for %@, window level %ld); not the "
                       @"field that has the input method",
                       Shown(bundleID),
                       Shown([[[_system applicationsOfFieldIn:bundleID] allObjects] componentsJoinedByString:@", "]),
                       (long)client.windowLevel);
        }
        [self settleField];
    }
    if (!_link.connected) [_link connect];
}

/// IMK may activate the next field before it deactivates the one before,
/// and the app knows a field by its application alone: a late `inactive`
/// of another field tells nothing, since the field that has the input
/// method stays.
- (void)clientDeactivated:(id<DWTextClient>)client {
    NSString *bundleID = client.clientBundleID ?: @"";
    DWLogEvent(@"deactivate: %@", [self describedField:bundleID]);
    if (client != _currentClient) {
        DWLogEvent(@"deactivate: %@ isn't the field that has the input method; nothing told", Shown(bundleID));
    }
    [_fields removeObjectIdenticalTo:client];
    [self settleField];
}

- (void)clientClosed:(id<DWTextClient>)client {
    if ([_fields indexOfObjectIdenticalTo:client] == NSNotFound) return;
    if (client == _currentClient) {
        DWLogEvent(@"closed: %@, the field that had the input method", Shown(_currentBundleID));
    }
    [_fields removeObjectIdenticalTo:client];
    [self settleField];
}

- (void)frontApplicationChanged {
    DWLogEvent(@"front: %@ (source %@)", Shown([_system frontmostApplicationID]),
               Shown([_system currentInputSourceID]));
    [self settleField];
}

- (void)sourceChanged {
    DWLogEvent(@"source: %@ (front %@)", Shown([_system currentInputSourceID]),
               Shown([_system frontmostApplicationID]));
}

- (void)applyLayout {
    NSString *reason = nil;
    BOOL ok = [_system setKeyboardLayoutOverrideWithID:_layoutSource reason:&reason];
    if (ok) {
        DWLogEvent(@"layout: override %@ applied", _layoutSource ?: @"cleared (macOS default)");
    } else {
        DWLogEvent(@"layout: override %@ failed: %@", _layoutSource ?: @"(default)", reason ?: @"?");
    }
}

#pragma mark - Messages

/// Keeps `message` until a text field gets the input method, at most
/// `clientWait`; a newer insert replaces an older one, which answers
/// `no_client` at once.
- (void)waitForClientWithInsert:(DWIncoming *)message {
    DWIncoming *older = _pendingInsert;
    if (older) {
        DWLogEvent(@"insert %lld failed: %@ (a newer insert came)", older.messageID, DWReasonNoClient);
        [_link send:[DWOutgoing insertedFailedWithID:older.messageID reason:DWReasonNoClient]];
    }
    _pendingInsert = message;
    uint64_t generation = ++_pendingGeneration;
    DWLogEvent(@"insert %lld: no text field yet, waiting up to %.0f ms", message.messageID, _clientWait * 1000.0);
    dispatch_queue_t queue = _link.deliveryQueue ?: dispatch_get_main_queue();
    __weak DWCore *weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(_clientWait * NSEC_PER_SEC)), queue, ^{
        [weakSelf pendingInsertTimedOut:generation];
    });
}

- (void)pendingInsertTimedOut:(uint64_t)generation {
    DWIncoming *pending = _pendingInsert;
    if (!pending || generation != _pendingGeneration) return;
    _pendingInsert = nil;
    DWLogEvent(@"insert %lld failed: %@", pending.messageID, DWReasonNoClient);
    [_link send:[DWOutgoing insertedFailedWithID:pending.messageID reason:DWReasonNoClient]];
}

- (void)handleInsert:(DWIncoming *)message {
    id<DWTextClient> client = _currentClient;
    if (!client) {
        [self waitForClientWithInsert:message];
        return;
    }
    NSString *bundleID = client.clientBundleID;
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    NSString *failure = [client insertText:message.text];
    double ms = MillisecondsSince(start);
    if (failure) {
        DWLogEvent(@"insert %lld into %@ failed: %@ (%.0f ms)", message.messageID, Shown(bundleID), failure, ms);
        [_link send:[DWOutgoing insertedFailedWithID:message.messageID reason:failure]];
        return;
    }
    DWLogEvent(@"insert %lld into %@ ok (%.0f ms, %@)", message.messageID, Shown(bundleID), ms, Measured(message.text));
    [_link send:[DWOutgoing insertedOKWithID:message.messageID client:bundleID]];
}

- (void)handleCatch:(DWIncoming *)message {
    if (message.keys.count == 0) {
        if (_catchState.armed) DWLogEvent(@"catch %lld: disarmed", message.messageID);
        [_catchState disarm];
        return;
    }
    [_catchState armWithID:message.messageID keys:message.keys holdMs:message.holdMs];
    DWLogEvent(@"catch %lld: armed for %lu key(s), holding up to %ld ms, field: %@", message.messageID,
               (unsigned long)message.keys.count, (long)message.holdMs,
               _currentClient ? Shown(_currentClient.clientBundleID) : @"none");
}

- (void)link:(DWLink *)link didReceiveMessage:(DWIncoming *)message {
    switch (message.kind) {
        case DWMessageInsert:
            [self handleInsert:message];
            break;
        case DWMessageLayout:
            _layoutSource = [message.source copy];
            DWLogEvent(@"layout: %@", _layoutSource ?: @"cleared");
            if (_currentClient) [self applyLayout];
            break;
        case DWMessageRestore:
            _restoreSource = [message.source copy];
            DWLogEvent(@"restore: %@", _restoreSource ?: @"cleared");
            break;
        case DWMessageCatch:
            [self handleCatch:message];
            break;
        case DWMessageRelease:
            [self link:link didReceiveRelease:message];
            break;
        case DWMessageQuit:
            DWLogEvent(@"quit: requested by DanyWhere");
            if (self.quitHandler) self.quitHandler();
            break;
        case DWMessageUnknown:
            break;
    }
}

- (void)link:(DWLink *)link didReceiveRelease:(DWIncoming *)message {
    // On the link's queue: the main thread may be waiting in handleKeyDown.
    if (![_holdGate releaseID:message.messageID text:message.text]) {
        // Too late (the hold timed out and said so) or unknown: nothing is
        // inserted, and the app inserts the text with `insert`.
        DWLogEvent(@"catch %lld: release dropped, no key is held for it (too late or unknown)", message.messageID);
        [_link send:[DWOutgoing heldWithID:message.messageID outcome:DWHeldNotHeld client:nil reason:nil]];
    }
}

- (void)linkDidConnect:(DWLink *)link {
    // DanyWhere (re)started while a text field has the input method.
    if (_currentClient) [_link send:[DWOutgoing activeWithClient:_currentClient.clientBundleID ?: @""]];
}

- (void)linkDidDisconnect:(DWLink *)link reason:(NSString *)reason {
    if (_pendingInsert) {
        // The app no longer waits for it and may insert the text another way.
        DWLogEvent(@"insert %lld: dropped, the link is gone", _pendingInsert.messageID);
        _pendingInsert = nil;
    }
    if (_catchState.armed) {
        DWLogEvent(@"catch %lld: disarmed, the link is gone", _catchState.armedID);
        [_catchState disarm];
    }
    NSString *restore = _restoreSource;
    _restoreSource = nil; // it belongs to the connection that sent it
    if (!restore) return;
    NSString *current = [_system currentInputSourceID];
    if (![current isEqualToString:_inputSourceID]) {
        DWLogEvent(@"restore: link lost while %@ is selected, nothing to restore", current ?: @"?");
        return;
    }
    NSString *why = nil;
    if ([_system selectInputSourceWithID:restore reason:&why]) {
        DWLogEvent(@"restore: link lost while selected, %@ selected again", restore);
    } else {
        DWLogEvent(@"restore: selecting %@ failed: %@", restore, why ?: @"?");
    }
}

#pragma mark - Keys

- (BOOL)handleKeyDownWithCode:(uint16_t)code
                modifierFlags:(NSUInteger)flags
                     isRepeat:(BOOL)isRepeat
                       client:(id<DWTextClient>)client {
    if ([_catchState swallowsRepeatOfCode:code isRepeat:isRepeat]) return YES;
    if (!isRepeat && _wentThroughAt != 0 && code == _wentThroughCode) {
        double since = MillisecondsSince(_wentThroughAt);
        if (since < kOnceMoreMs) {
            DWLogEvent(@"catch %lld: the key came once more, %.0f ms after handleEvent gave it back", _wentThroughID,
                       since);
        }
        _wentThroughAt = 0;
    }
    if (!_catchState.armed) return NO;
    long long catchID = _catchState.armedID;
    NSInteger holdMs = _catchState.holdMs;
    if (![_catchState takeKeyCode:code modifierFlags:flags isRepeat:isRepeat hasClient:client != nil]) return NO;

    NSString *bundleID = Shown(client.clientBundleID);
    // Numbers only: whether the application went on with the key while it
    // was held (the test stand saw its line break before the text).
    NSInteger lengthBefore = client.fieldLength, caretBefore = client.caretLocation;
    [_holdGate beginForID:catchID];
    [_link send:[DWOutgoing caughtWithID:catchID code:code mods:DWChordModifiers(flags)]];
    DWLogEvent(@"catch %lld: caught in %@, holding the key up to %ld ms (field length %ld, caret %ld)", catchID,
               bundleID, (long)holdMs, (long)lengthBefore, (long)caretBefore);

    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    NSString *text = nil;
    DWHoldOutcome outcome = [_holdGate waitMilliseconds:holdMs text:&text];
    double waited = MillisecondsSince(start);
    NSInteger lengthAfter = client.fieldLength, caretAfter = client.caretLocation;
    if (lengthAfter == lengthBefore && caretAfter == caretBefore) {
        DWLogEvent(@"catch %lld: the field didn't change while the key was held", catchID);
    } else {
        DWLogEvent(@"catch %lld: the field changed while the key was held (length %ld -> %ld, caret %ld -> %ld): %@ "
                   @"went on without waiting for the input method",
                   catchID, (long)lengthBefore, (long)lengthAfter, (long)caretBefore, (long)caretAfter, bundleID);
    }
    if (outcome == DWHoldTimedOut) {
        DWLogEvent(@"catch %lld: timed out after %.0f ms, key swallowed (the text comes with insert)", catchID, waited);
        [_link send:[DWOutgoing heldWithID:catchID outcome:DWHeldTimedOut client:nil reason:nil]];
        return [self giveBack:YES catchID:catchID code:code];
    }
    if (text.length == 0) {
        // The app had disarmed when the press came: nothing to insert, and
        // the key goes through as if nothing had been armed.
        DWLogEvent(@"catch %lld: released after %.0f ms without a text; key goes through", catchID, waited);
        [_link send:[DWOutgoing heldWithID:catchID outcome:DWHeldReleased client:client.clientBundleID reason:nil]];
        return [self giveBack:NO catchID:catchID code:code];
    }
    CFAbsoluteTime insertStart = CFAbsoluteTimeGetCurrent();
    NSString *failure = [client insertText:text];
    if (failure) {
        // The key without its text would send what the field holds without
        // the dictation: it is swallowed, and the app goes on as after a
        // failed `insert`.
        DWLogEvent(@"catch %lld: released after %.0f ms, insert into %@ failed: %@; key swallowed", catchID, waited,
                   bundleID, failure);
        [_link send:[DWOutgoing heldWithID:catchID outcome:DWHeldInsertFailed client:nil reason:failure]];
        return [self giveBack:YES catchID:catchID code:code];
    }
    DWLogEvent(@"catch %lld: released after %.0f ms, inserted into %@ (%.0f ms, %@); key goes through", catchID,
               waited, bundleID, MillisecondsSince(insertStart), Measured(text));
    [_link send:[DWOutgoing heldWithID:catchID outcome:DWHeldReleased client:client.clientBundleID reason:nil]];
    return [self giveBack:NO catchID:catchID code:code];
}

/// What handleEvent returns for a held key, logged with the moment it goes
/// back to IMK; a key that goes through is remembered for a press of it
/// that comes once more.
- (BOOL)giveBack:(BOOL)swallowed catchID:(long long)catchID code:(uint16_t)code {
    DWLogEvent(@"catch %lld: handleEvent %@ at %@", catchID,
               swallowed ? @"swallowed the key (YES)" : @"gave the key back (NO)", ClockTime());
    if (swallowed) {
        _wentThroughAt = 0;
    } else {
        _wentThroughID = catchID;
        _wentThroughCode = code;
        _wentThroughAt = CFAbsoluteTimeGetCurrent();
    }
    return swallowed;
}

@end
