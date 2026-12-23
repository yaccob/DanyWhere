// What the input method does with the app's messages, over a real socket to
// an in-process fake DanyWhere, with a fake text field and fake input
// sources. The test's serial delivery queue stands in for the main thread.

#import "DWTest.h"
#import "DWTestSupport.h"

#import "DWCore.h"
#import "DWLog.h"

static const NSTimeInterval kWait = 3;
static NSString *const kOwnID = @"com.example.app.inputmethod.DanyWhere";
static NSString *const kGerman = @"com.apple.keylayout.German";

@interface DWCoreRig : NSObject
@property (nonatomic, strong) DWTestServer *server;
@property (nonatomic, strong) DWCore *core;
@property (nonatomic, strong) DWFakeSystem *system;
@property (nonatomic, strong) dispatch_queue_t queue;
@property (atomic) int quits;
@end

@implementation DWCoreRig

+ (instancetype)rigWithTag:(NSString *)tag {
    DWCoreRig *rig = [[DWCoreRig alloc] init];
    NSString *path = DWTestSocketPath(tag);
    rig.server = [[DWTestServer alloc] initWithPath:path];
    rig.system = [[DWFakeSystem alloc] init];
    rig.queue = dispatch_queue_create("test.main", DISPATCH_QUEUE_SERIAL);
    DWLink *link = [[DWLink alloc] initWithSocketPath:path
                                                hello:[DWOutgoing helloWithVersion:@"1.2.3" pid:77]
                                            peerCheck:^BOOL(int fd, NSString **reason) { return YES; }];
    link.deliveryQueue = rig.queue;
    rig.core = [[DWCore alloc] initWithInputSourceID:kOwnID link:link system:rig.system];
    __weak DWCoreRig *weakRig = rig;
    rig.core.quitHandler = ^{ weakRig.quits++; };
    return rig;
}

/// Runs `block` on the stand-in main thread and waits for it.
- (void)onMain:(dispatch_block_t)block {
    dispatch_sync(self.queue, block);
}

- (BOOL)connect {
    [self.core.link connect];
    if (![self.server acceptWithin:kWait]) return NO;
    if (![[self.server readLineWithin:kWait] isEqualToString:@"{\"type\":\"hello\",\"version\":\"1.2.3\",\"pid\":77}"]) return NO;
    DWLink *link = self.core.link;
    if (!DWWaitUntil(kWait, ^BOOL { return link.connected; })) return NO;
    [self settle];
    return YES;
}

/// Lets everything sent so far reach the core.
- (void)settle {
    [self.core.link sync:^{}];
    [self onMain:^{}];
}

/// Waits until `condition`, checked on the stand-in main thread, holds.
- (BOOL)waitOnMain:(BOOL (^)(void))condition {
    return DWWaitUntil(kWait, ^BOOL {
        __block BOOL holds = NO;
        [self onMain:^{ holds = condition(); }];
        return holds;
    });
}

- (NSString *)nextLine {
    return [self.server readLineWithin:kWait];
}

- (void)tearDown {
    [self.core.link disconnect];
    [self.core.link sync:^{}];
    [self onMain:^{}];
    [self.server stop];
}

@end

static DWFakeClient *TextEdit(void) {
    return [[DWFakeClient alloc] initWithBundleID:@"com.apple.TextEdit"];
}

// --- Clients and insert ---------------------------------------------------------

DW_TEST(core_insert_without_a_client_answers_no_client) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"noclient"];
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"…\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":false,\"reason\":\"no_client\"}");
    [rig tearDown];
}

DW_TEST(core_insert_waits_briefly_for_a_text_field) {
    // The app selects the source and sends `insert` at once; macOS activates
    // the input method for the field a moment later.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"waitfield"];
    rig.core.clientWait = 2;
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"Hallo\"}"]);
    // No answer while it waits for a field (this also gives the insert time
    // to reach the core before the field comes).
    CHECK_EQ_OBJ([rig.server readLineWithin:0.5], nil);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ(client.inserted, @[@"Hallo"]);
    [rig tearDown];
}

DW_TEST(core_a_waiting_insert_ends_with_the_link) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"waitlost"];
    rig.core.clientWait = 2;
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"Hallo\"}"]);
    CHECK_EQ_OBJ([rig.server readLineWithin:0.5], nil);
    [rig.core.link disconnect];
    [rig.core.link sync:^{}];
    [rig onMain:^{}];
    // A text field after the link broke gets nothing: the app no longer
    // waits for this insert and may have inserted the text another way.
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig settle];
    CHECK_EQ_INT(client.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_activate_sends_active_and_insert_goes_into_that_field) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"insert"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"Hallo Welt\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ(client.inserted, @[@"Hallo Welt"]);
    [rig tearDown];
}

DW_TEST(core_insert_failure_answers_its_reason) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"fail"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    client.failure = DWReasonError;
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":8,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":8,\"ok\":false,\"reason\":\"error\"}");
    client.failure = DWReasonNoClient; // the controller lost its IMK client
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":9,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":9,\"ok\":false,\"reason\":\"no_client\"}");
    [rig tearDown];
}

DW_TEST(core_deactivate_sends_inactive_and_forgets_the_field) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"deact"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    [rig onMain:^{ [rig.core clientDeactivated:client]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inactive\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":false,\"reason\":\"no_client\"}");
    CHECK_EQ_INT(client.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_late_deactivate_of_an_older_field_keeps_the_newer) {
    // IMK may activate the next field before it deactivates the previous
    // one. Only the field that has the input method is told as gone: the
    // app knows a field by its application alone, and two fields of one
    // application (two TextEdit windows, the field after a source change)
    // would leave it without one (test stand, 2026-12-19).
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"order"];
    CHECK([rig connect]);
    DWFakeClient *older = TextEdit();
    DWFakeClient *newer = TextEdit();
    [rig onMain:^{
        [rig.core clientActivated:older];
        [rig.core clientActivated:newer];
        [rig.core clientDeactivated:older];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    // No `inactive` came before the answer.
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ(newer.inserted, @[@"x"]);
    CHECK_EQ_INT(older.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_late_deactivate_of_another_app_s_field_tells_nothing) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"order2"];
    CHECK([rig connect]);
    DWFakeClient *older = TextEdit();
    DWFakeClient *newer = [[DWFakeClient alloc] initWithBundleID:@"com.microsoft.teams2"];
    [rig onMain:^{
        [rig.core clientActivated:older];
        [rig.core clientActivated:newer];
        [rig.core clientDeactivated:older];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.microsoft.teams2\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.microsoft.teams2\"}");
    CHECK_EQ_OBJ(newer.inserted, @[@"x"]);
    [rig tearDown];
}

DW_TEST(core_closed_field_that_had_the_input_method_is_told_as_gone) {
    // Closed without a deactivate: the app would otherwise leave an end key
    // to a field that is gone.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"closed"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    [rig onMain:^{ [rig.core clientClosed:client]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inactive\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":false,\"reason\":\"no_client\"}");
    [rig tearDown];
}

DW_TEST(core_closed_field_without_the_input_method_tells_nothing) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"closed2"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    DWFakeClient *other = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    [rig onMain:^{ [rig.core clientClosed:other]; }];
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    [rig tearDown];
}

// --- The application in front --------------------------------------------------------

static NSString *const kKeyboardPane = @"com.apple.Keyboard-Settings.extension";

DW_TEST(core_an_insert_goes_into_the_field_of_the_application_in_front) {
    // Test stand, 2026-12-19: selecting the source activated TextEdit's field
    // and, in the same instant, the field of System Settings' Keyboard pane
    // open behind it; TextEdit's was deactivated 43 ms later. The text went
    // into the pane. A field of an application behind is never the one the
    // input method has.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"front"];
    rig.system.front = @"com.apple.TextEdit";
    CHECK([rig connect]);
    DWFakeClient *front = TextEdit();
    DWFakeClient *behind = [[DWFakeClient alloc] initWithBundleID:kKeyboardPane];
    [rig onMain:^{
        [rig.core clientActivated:front];
        [rig.core clientActivated:behind];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    // No `active` for the pane came before the answer.
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ(front.inserted, @[@"x"]);
    // TextEdit's field goes; the pane's is still active, and gets nothing.
    [rig onMain:^{ [rig.core clientDeactivated:front]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inactive\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":8,\"text\":\"y\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":8,\"ok\":false,\"reason\":\"no_client\"}");
    CHECK_EQ_INT(behind.insertCalls, 0);
    [rig tearDown];
}

static NSString *const kSpotlight = @"com.apple.Spotlight";
static NSString *const kSavePanel = @"com.apple.appkit.xpc.openAndSavePanelService";

DW_TEST(core_a_panel_in_front_of_the_application_takes_the_text) {
    // Spotlight, Raycast and Alfred take the keys without coming to the
    // front, and the application's own field may stay activated behind
    // them: the text goes where the person types, into the panel.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"panel"];
    rig.system.front = @"com.apple.TextEdit";
    rig.system.fieldOwners = @{kSpotlight: @""};
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    DWFakeClient *spotlight = [[DWFakeClient alloc] initWithBundleID:kSpotlight];
    [rig onMain:^{ [rig.core clientActivated:textEdit]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    [rig onMain:^{ [rig.core clientActivated:spotlight]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.Spotlight\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.Spotlight\"}");
    CHECK_EQ_OBJ(spotlight.inserted, @[@"x"]);
    CHECK_EQ_INT(textEdit.insertCalls, 0);
    // The panel closes: TextEdit's field, still activated, has it again.
    [rig onMain:^{ [rig.core clientDeactivated:spotlight]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    [rig tearDown];
}

DW_TEST(core_a_save_panel_of_the_application_in_front_takes_the_text) {
    // A sandboxed application's save panel is a process of its own that
    // works for the application in front.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"save"];
    rig.system.front = @"com.apple.TextEdit";
    rig.system.fieldOwners = @{kSavePanel: @"com.apple.TextEdit"};
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    DWFakeClient *panel = [[DWFakeClient alloc] initWithBundleID:kSavePanel];
    [rig onMain:^{
        [rig.core clientActivated:textEdit];
        [rig.core clientActivated:panel];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.appkit.xpc.openAndSavePanelService\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.appkit.xpc.openAndSavePanelService\"}");
    CHECK_EQ_OBJ(panel.inserted, @[@"x"]);
    CHECK_EQ_INT(textEdit.insertCalls, 0);
    [rig tearDown];
}

static NSString *const kLauncher = @"com.example.Launcher";

DW_TEST(core_a_floating_panel_of_an_application_behind_takes_the_text) {
    // A regular application's panel that takes the keys without bringing
    // its application to the front (a launcher on a shortcut, a password
    // manager's quick access) floats above the ordinary windows; the field
    // of the application in front may stay activated behind it.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"floating"];
    rig.system.front = @"com.apple.TextEdit";
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    DWFakeClient *panel = [[DWFakeClient alloc] initWithBundleID:kLauncher];
    panel.windowLevel = 3; // NSFloatingWindowLevel
    [rig onMain:^{ [rig.core clientActivated:textEdit]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    [rig onMain:^{ [rig.core clientActivated:panel]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.example.Launcher\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.example.Launcher\"}");
    CHECK_EQ_OBJ(panel.inserted, @[@"x"]);
    CHECK_EQ_INT(textEdit.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_an_ordinary_window_of_an_application_behind_takes_nothing) {
    // The same application's ordinary window behind TextEdit is no field
    // the person types into, though it was activated last.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"ordinary"];
    rig.system.front = @"com.apple.TextEdit";
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    DWFakeClient *behind = [[DWFakeClient alloc] initWithBundleID:kLauncher];
    [rig onMain:^{
        [rig.core clientActivated:textEdit];
        [rig.core clientActivated:behind];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_INT(behind.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_a_save_panel_counts_for_the_application_in_front_among_the_others_of_its_service) {
    // The save panels' service runs once per sandboxed application, in any
    // order: the one listed first works for Preview, behind; another one
    // for TextEdit, in front. TextEdit's save panel takes the text.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"services"];
    rig.system.front = @"com.apple.TextEdit";
    rig.system.fieldOwners = @{kSavePanel: @[@"com.apple.Preview", @"com.apple.TextEdit"]};
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    DWFakeClient *panel = [[DWFakeClient alloc] initWithBundleID:kSavePanel];
    [rig onMain:^{
        [rig.core clientActivated:textEdit];
        [rig.core clientActivated:panel];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.appkit.xpc.openAndSavePanelService\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.appkit.xpc.openAndSavePanelService\"}");
    CHECK_EQ_OBJ(panel.inserted, @[@"x"]);
    CHECK_EQ_INT(textEdit.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_a_save_panel_of_a_service_that_works_only_for_applications_behind_takes_nothing) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"servicesbehind"];
    rig.system.front = @"com.apple.TextEdit";
    rig.system.fieldOwners = @{kSavePanel: @[@"com.apple.Preview", @"?"]};
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    DWFakeClient *panel = [[DWFakeClient alloc] initWithBundleID:kSavePanel];
    [rig onMain:^{
        [rig.core clientActivated:textEdit];
        [rig.core clientActivated:panel];
    }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_INT(panel.insertCalls, 0);
    [rig tearDown];
}

DW_TEST(core_a_process_that_works_for_an_application_behind_or_for_nobody_known_takes_nothing) {
    // The pane of System Settings open behind TextEdit works for System
    // Settings; a process that can't be told is no field to type into.
    for (NSString *owner in @[@"com.apple.systempreferences", @"?"]) {
        DWCoreRig *rig = [DWCoreRig rigWithTag:@"behind"];
        rig.system.front = @"com.apple.TextEdit";
        rig.system.fieldOwners = @{kKeyboardPane: owner};
        CHECK([rig connect]);
        DWFakeClient *front = TextEdit();
        DWFakeClient *behind = [[DWFakeClient alloc] initWithBundleID:kKeyboardPane];
        [rig onMain:^{
            [rig.core clientActivated:front];
            [rig.core clientActivated:behind];
        }];
        CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
        CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"x\"}"]);
        CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
        CHECK_EQ_INT(behind.insertCalls, 0);
        [rig tearDown];
    }
}

DW_TEST(core_the_field_of_the_application_that_comes_to_the_front_is_told) {
    // IMK may activate the field of the application that comes to the front
    // before the input method hears that it is in front.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"front2"];
    rig.system.front = @"com.example.app";
    CHECK([rig connect]);
    DWFakeClient *textEdit = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:textEdit]; }];
    CHECK_EQ_OBJ([rig.server readLineWithin:0.3], nil);
    rig.system.front = @"com.apple.TextEdit";
    [rig onMain:^{ [rig.core frontApplicationChanged]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    // And the other way round: it goes to the back, its field is gone.
    rig.system.front = @"com.apple.finder";
    [rig onMain:^{ [rig.core frontApplicationChanged]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inactive\",\"client\":\"com.apple.TextEdit\"}");
    [rig tearDown];
}

DW_TEST(core_a_waiting_insert_takes_no_field_of_an_application_behind) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"front3"];
    rig.system.front = @"com.apple.TextEdit";
    rig.core.clientWait = 2;
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":7,\"text\":\"Hallo\"}"]);
    CHECK_EQ_OBJ([rig.server readLineWithin:0.5], nil);
    DWFakeClient *behind = [[DWFakeClient alloc] initWithBundleID:kKeyboardPane];
    DWFakeClient *front = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:behind]; }];
    CHECK_EQ_OBJ([rig.server readLineWithin:0.3], nil);
    [rig onMain:^{ [rig.core clientActivated:front]; }];
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":7,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_INT(behind.insertCalls, 0);
    CHECK_EQ_OBJ(front.inserted, @[@"Hallo"]);
    [rig tearDown];
}

DW_TEST(core_log_names_the_front_application_and_the_source_at_each_field) {
    // What the test stand needs to tell why a field lost the input method
    // during a recording: which application was in front and which source
    // was selected at each activate, deactivate and change of either.
    NSString *dir = [NSTemporaryDirectory() stringByAppendingPathComponent:
                                                [NSString stringWithFormat:@"dwim-flog-%d", getpid()]];
    NSString *path = [dir stringByAppendingPathComponent:@"input-method.log"];
    [[NSFileManager defaultManager] removeItemAtPath:dir error:NULL];
    [[DWLog shared] configureWithPath:path maxBytes:1 << 20];

    DWCoreRig *rig = [DWCoreRig rigWithTag:@"flog"];
    rig.system.front = @"com.apple.TextEdit";
    rig.system.current = kOwnID;
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    rig.system.current = @"com.apple.keylayout.US";
    [rig onMain:^{ [rig.core sourceChanged]; }];
    [rig onMain:^{ [rig.core clientDeactivated:client]; }];
    rig.system.front = @"com.apple.finder";
    [rig onMain:^{ [rig.core frontApplicationChanged]; }];
    [rig settle];
    [[DWLog shared] flush];
    [[DWLog shared] configureWithPath:nil maxBytes:0];

    NSString *log = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    NSArray<NSString *> *lines = @[
        @"activate: com.apple.TextEdit (front com.apple.TextEdit, source com.example.app.inputmethod.DanyWhere)",
        @"source: com.apple.keylayout.US (front com.apple.TextEdit)",
        @"deactivate: com.apple.TextEdit (front com.apple.TextEdit, source com.apple.keylayout.US)",
        @"front: com.apple.finder (source com.apple.keylayout.US)",
    ];
    for (NSString *line in lines) {
        BOOL found = [log rangeOfString:line].location != NSNotFound;
        DWTestCheck(found, "log has the line", __FILE__, __LINE__, found ? nil : line);
    }
    [rig tearDown];
    [[NSFileManager defaultManager] removeItemAtPath:dir error:NULL];
}

DW_TEST(core_after_connecting_reports_the_active_field) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"late"];
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }]; // before any link: nothing to send
    // activateServer while not connected starts a connection by itself.
    CHECK([rig.server acceptWithin:kWait]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"hello\",\"version\":\"1.2.3\",\"pid\":77}");
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"active\",\"client\":\"com.apple.TextEdit\"}");
    [rig tearDown];
}

// --- Reconnecting -------------------------------------------------------------------

DW_TEST(core_tick_connects_only_while_its_source_is_selected) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"tick"];
    rig.system.current = @"com.apple.keylayout.German";
    [rig onMain:^{ [rig.core tick]; }];
    [rig.core.link sync:^{}];
    CHECK(![rig.server acceptWithin:0.3]);
    rig.system.current = kOwnID;
    [rig onMain:^{ [rig.core tick]; }];
    CHECK([rig.server acceptWithin:kWait]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"hello\",\"version\":\"1.2.3\",\"pid\":77}");
    CHECK(DWWaitUntil(kWait, ^BOOL { return rig.core.link.connected; }));
    // Connected: a tick does not connect again.
    [rig onMain:^{ [rig.core tick]; }];
    [rig.core.link sync:^{}];
    CHECK(![rig.server acceptWithin:0.3]);
    [rig tearDown];
}

// --- Layout and restore ---------------------------------------------------------------

DW_TEST(core_layout_applies_now_when_active_and_on_every_activate) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"layout"];
    CHECK([rig connect]);
    rig.system.current = kOwnID;
    // Not active: only remembered.
    CHECK([rig.server sendLine:@"{\"type\":\"layout\",\"source\":\"com.apple.keylayout.German\"}"]);
    CHECK([rig waitOnMain:^BOOL { return [rig.core.layoutSource isEqualToString:kGerman]; }]);
    CHECK_EQ_INT(rig.system.overrides.count, 0);
    // activateServer applies it.
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    CHECK_EQ_OBJ(rig.system.overrides, @[kGerman]);
    // A new layout while active applies at once.
    CHECK([rig.server sendLine:@"{\"type\":\"layout\",\"source\":\"com.apple.keylayout.Swiss German\"}"]);
    CHECK([rig waitOnMain:^BOOL { return rig.system.overrides.count == 2; }]);
    CHECK_EQ_OBJ(rig.system.overrides, (@[kGerman, @"com.apple.keylayout.Swiss German"]));
    // null clears: back to macOS's default now, nothing on the next activate.
    CHECK([rig.server sendLine:@"{\"type\":\"layout\",\"source\":null}"]);
    CHECK([rig waitOnMain:^BOOL { return rig.system.overrides.count == 3; }]);
    CHECK_EQ_OBJ(rig.system.overrides, (@[kGerman, @"com.apple.keylayout.Swiss German", [NSNull null]]));
    __block NSString *layout = @"not cleared";
    [rig onMain:^{ layout = rig.core.layoutSource; }];
    CHECK(layout == nil);
    [rig onMain:^{
        [rig.core clientDeactivated:client];
        [rig.core clientActivated:client];
    }];
    CHECK_EQ_INT(rig.system.overrides.count, 3);
    [rig tearDown];
}

DW_TEST(core_link_loss_selects_the_restore_source_while_selected) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"restore"];
    CHECK([rig connect]);
    rig.system.current = kOwnID;
    CHECK([rig.server sendLine:@"{\"type\":\"restore\",\"source\":\"com.apple.keylayout.German\"}"]);
    [rig settle];
    [rig.server stop]; // DanyWhere crashed or quit
    CHECK(DWWaitUntil(kWait, ^BOOL { return rig.system.selected.count == 1; }));
    CHECK_EQ_OBJ(rig.system.selected, @[kGerman]);
    [rig onMain:^{}];
    __block NSString *restore = @"not cleared";
    [rig onMain:^{ restore = rig.core.restoreSource; }];
    CHECK(restore == nil); // used once
}

DW_TEST(core_link_loss_leaves_another_source_alone) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"other"];
    CHECK([rig connect]);
    rig.system.current = @"com.apple.keylayout.US"; // the user switched by hand
    CHECK([rig.server sendLine:@"{\"type\":\"restore\",\"source\":\"com.apple.keylayout.German\"}"]);
    [rig settle];
    [rig.server stop];
    CHECK(DWWaitUntil(kWait, ^BOOL { return !rig.core.link.connected; }));
    [rig onMain:^{}];
    CHECK_EQ_INT(rig.system.selected.count, 0);
}

DW_TEST(core_restore_null_clears_it) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"rnull"];
    CHECK([rig connect]);
    rig.system.current = kOwnID;
    CHECK([rig.server sendLine:@"{\"type\":\"restore\",\"source\":\"com.apple.keylayout.German\"}"]);
    CHECK([rig.server sendLine:@"{\"type\":\"restore\",\"source\":null}"]);
    [rig settle];
    [rig.server stop];
    CHECK(DWWaitUntil(kWait, ^BOOL { return !rig.core.link.connected; }));
    [rig onMain:^{}];
    CHECK_EQ_INT(rig.system.selected.count, 0);
}

// --- Stage 2 ----------------------------------------------------------------------------

static BOOL WaitArmed(DWCoreRig *rig, BOOL armed) {
    return DWWaitUntil(kWait, ^BOOL {
        __block BOOL now = NO;
        [rig onMain:^{ now = rig.core.catchState.armed; }];
        return now == armed;
    });
}

DW_TEST(core_keys_pass_through_without_a_catch) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"pass"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    __block BOOL swallowed = YES;
    [rig onMain:^{
        swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client] ||
                    [rig.core handleKeyDownWithCode:0 modifierFlags:0 isRepeat:NO client:client];
    }];
    CHECK(!swallowed);
    CHECK([rig.server readLineWithin:0.3] == nil); // nothing reported
    [rig tearDown];
}

DW_TEST(core_catch_release_inserts_and_lets_the_key_through) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"catch"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":9,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":3000}"]);
    CHECK(WaitArmed(rig, YES));
    __block BOOL swallowed = YES;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(rig.queue, ^{ // the main thread, held inside handleEvent:client:
        swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        dispatch_semaphore_signal(done);
    });
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"caught\",\"id\":9,\"code\":36,\"mods\":0}");
    CHECK_EQ_INT(client.insertCalls, 0);
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":9,\"text\":\"Hallo\"}"]);
    CHECK(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0);
    CHECK(!swallowed);
    CHECK_EQ_OBJ(client.inserted, @[@"Hallo"]);
    // The app learns that the text is in and the key went through.
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"held\",\"id\":9,\"outcome\":\"released\",\"client\":\"com.apple.TextEdit\"}");
    CHECK(WaitArmed(rig, NO)); // one press per catch
    [rig tearDown];
}

DW_TEST(core_catch_without_release_swallows_the_key) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"timeout"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":10,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":150}"]);
    CHECK(WaitArmed(rig, YES));
    __block BOOL swallowed = NO;
    NSDate *start = [NSDate date];
    [rig onMain:^{ swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client]; }];
    double ms = [[NSDate date] timeIntervalSinceDate:start] * 1000;
    CHECK(swallowed);
    CHECK(ms >= 120);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"caught\",\"id\":10,\"code\":36,\"mods\":0}");
    // The app hears that the key was swallowed,
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"held\",\"id\":10,\"outcome\":\"timed_out\"}");
    // a release after it is answered without inserting anything,
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":10,\"text\":\"zu spät\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"held\",\"id\":10,\"outcome\":\"not_held\"}");
    CHECK_EQ_INT(client.insertCalls, 0);
    // and the text comes with insert.
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":11,\"text\":\"zu spät\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"inserted\",\"id\":11,\"ok\":true,\"client\":\"com.apple.TextEdit\"}");
    CHECK_EQ_OBJ(client.inserted, @[@"zu spät"]); // once, from insert
    [rig tearDown];
}

DW_TEST(core_a_release_whose_text_doesnt_go_in_keeps_the_key) {
    // Enter without the dictation would send what the field holds without it.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"relfail"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    client.failure = DWReasonError;
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":14,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":3000}"]);
    CHECK(WaitArmed(rig, YES));
    __block BOOL swallowed = NO;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(rig.queue, ^{
        swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        dispatch_semaphore_signal(done);
    });
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"caught\",\"id\":14,\"code\":36,\"mods\":0}");
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":14,\"text\":\"Hallo\"}"]);
    CHECK(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0);
    CHECK(swallowed);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"held\",\"id\":14,\"outcome\":\"insert_failed\",\"reason\":\"error\"}");
    [rig tearDown];
}

DW_TEST(core_an_empty_release_lets_the_key_through_without_inserting) {
    // The app had disarmed when the press came (the recording ended): it
    // answers at once with no text, and the key goes to the field as if
    // nothing had been armed (PROTOCOL.md, "release").
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"relempty"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":16,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":3000}"]);
    CHECK(WaitArmed(rig, YES));
    __block BOOL swallowed = YES;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(rig.queue, ^{
        swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        dispatch_semaphore_signal(done);
    });
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"caught\",\"id\":16,\"code\":36,\"mods\":0}");
    NSDate *start = [NSDate date];
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":16,\"text\":\"\"}"]);
    CHECK(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0);
    CHECK([[NSDate date] timeIntervalSinceDate:start] < 1.0); // not the hold's 3 s
    CHECK(!swallowed);
    CHECK_EQ_INT(client.insertCalls, 0);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"held\",\"id\":16,\"outcome\":\"released\",\"client\":\"com.apple.TextEdit\"}");
    [rig tearDown];
}

DW_TEST(core_a_release_without_any_hold_is_answered_not_held) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"relnone"];
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":15,\"text\":\"Hallo\"}"]);
    CHECK_EQ_OBJ([rig nextLine], @"{\"type\":\"held\",\"id\":15,\"outcome\":\"not_held\"}");
    [rig tearDown];
}

DW_TEST(core_the_repeats_of_a_caught_key_are_swallowed) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"repeat"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":16,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":3000}"]);
    CHECK(WaitArmed(rig, YES));
    __block BOOL swallowed = YES;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(rig.queue, ^{
        swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        dispatch_semaphore_signal(done);
    });
    [rig nextLine]; // caught
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":16,\"text\":\"Hallo\"}"]);
    CHECK(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0);
    CHECK(!swallowed);
    // The person still holds Enter: its repeats go nowhere,
    __block BOOL repeat = NO, next = YES, again = YES;
    [rig onMain:^{
        repeat = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:YES client:client];
        // a fresh press is the person's,
        next = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        // and so are its repeats.
        again = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:YES client:client];
    }];
    CHECK(repeat);
    CHECK(!next);
    CHECK(!again);
    [rig tearDown];
}

/// Runs `block` with the log written to a file of its own, and gives back
/// what it wrote.
static NSString *LogDuring(NSString *tag, void (^block)(void)) {
    NSString *dir = [NSTemporaryDirectory() stringByAppendingPathComponent:
                                                [NSString stringWithFormat:@"dwim-%@-%d", tag, getpid()]];
    NSString *path = [dir stringByAppendingPathComponent:@"input-method.log"];
    [[NSFileManager defaultManager] removeItemAtPath:dir error:NULL];
    [[DWLog shared] configureWithPath:path maxBytes:1 << 20];
    block();
    [[DWLog shared] flush];
    [[DWLog shared] configureWithPath:nil maxBytes:0];
    NSString *log = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    [[NSFileManager defaultManager] removeItemAtPath:dir error:NULL];
    return log ?: @"";
}

static BOOL LogHas(NSString *log, NSString *part) {
    return [log rangeOfString:part].location != NSNotFound;
}

/// Catches Return in `client` for catch `catchID`, holds it, runs `whileHeld`
/// on the test's thread and releases it with `text`; YES where the key was
/// swallowed.
static BOOL CatchAndRelease(DWCoreRig *rig, DWFakeClient *client, long long catchID, NSString *text,
                            void (^whileHeld)(void)) {
    NSString *arm = [NSString stringWithFormat:
                                  @"{\"type\":\"catch\",\"id\":%lld,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":3000}",
                                  catchID];
    if (![rig.server sendLine:arm] || !WaitArmed(rig, YES)) return NO;
    __block BOOL swallowed = YES;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(rig.queue, ^{
        swallowed = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        dispatch_semaphore_signal(done);
    });
    [rig nextLine]; // caught
    if (whileHeld) whileHeld();
    [rig.server sendLine:[NSString stringWithFormat:@"{\"type\":\"release\",\"id\":%lld,\"text\":\"%@\"}", catchID, text]];
    dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
    [rig nextLine]; // held
    return swallowed;
}

DW_TEST(core_the_log_says_when_handle_event_gave_the_key_back) {
    // The test stand saw the key's line break before the text after a hold
    // of 3 s: the log tells when the input method gave the key back, and
    // whether the field had changed meanwhile.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"retlog"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    client.fieldLength = 12;
    client.caretLocation = 12;
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    NSString *log = LogDuring(@"retlog", ^{ CatchAndRelease(rig, client, 21, @"Hallo", nil); });
    CHECK(LogHas(log, @"catch 21: caught in com.apple.TextEdit, holding the key up to 3000 ms (field length 12, caret 12)"));
    CHECK(LogHas(log, @"catch 21: the field didn't change while the key was held"));
    CHECK(LogHas(log, @"catch 21: handleEvent gave the key back (NO) at "));
    [rig tearDown];
}

DW_TEST(core_a_field_that_changed_while_the_key_was_held_is_logged) {
    // An application that stops waiting for the input method handles the
    // key itself: its line break is in the field before the text.
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"chglog"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    client.fieldLength = 12;
    client.caretLocation = 12;
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    NSString *log = LogDuring(@"chglog", ^{
        CatchAndRelease(rig, client, 22, @"Hallo", ^{
            client.fieldLength = 13;
            client.caretLocation = 13;
        });
    });
    CHECK(LogHas(log, @"catch 22: the field changed while the key was held (length 12 -> 13, caret 12 -> 13): "
                      @"com.apple.TextEdit went on without waiting for the input method"));
    CHECK(!LogHas(log, @"catch 22: the field didn't change"));
    [rig tearDown];
}

DW_TEST(core_the_key_coming_once_more_after_it_went_through_is_logged) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"againlog"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    __block BOOL swallowedAgain = YES;
    NSString *log = LogDuring(@"againlog", ^{
        CatchAndRelease(rig, client, 23, @"Hallo", nil);
        [rig onMain:^{
            swallowedAgain = [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        }];
        [rig settle];
    });
    CHECK(!swallowedAgain); // a press of the person's, as before
    CHECK(LogHas(log, @"catch 23: the key came once more, "));
    [rig tearDown];
}

DW_TEST(core_a_timed_out_hold_logs_when_handle_event_swallowed_the_key) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"tolog"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    NSString *log = LogDuring(@"tolog", ^{
        [rig.server sendLine:@"{\"type\":\"catch\",\"id\":24,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":100}"];
        WaitArmed(rig, YES);
        [rig onMain:^{ [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client]; }];
        [rig settle];
    });
    CHECK(LogHas(log, @"catch 24: handleEvent swallowed the key (YES) at "));
    [rig tearDown];
}

DW_TEST(core_catch_disarm_and_link_loss) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"disarm"];
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":12,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":500}"]);
    CHECK(WaitArmed(rig, YES));
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":12,\"keys\":[]}"]);
    CHECK(WaitArmed(rig, NO));
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":13,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":500}"]);
    CHECK(WaitArmed(rig, YES));
    [rig.server stop]; // whoever armed it is gone
    CHECK(WaitArmed(rig, NO));
}

DW_TEST(core_quit_calls_the_quit_handler) {
    DWCoreRig *rig = [DWCoreRig rigWithTag:@"quit"];
    CHECK([rig connect]);
    CHECK([rig.server sendLine:@"{\"type\":\"quit\"}"]);
    CHECK(DWWaitUntil(kWait, ^BOOL { return rig.quits == 1; }));
    [rig tearDown];
}

// --- The log ---------------------------------------------------------------------------------

DW_TEST(core_log_has_events_but_never_text) {
    NSString *dir = [NSTemporaryDirectory() stringByAppendingPathComponent:
                                                [NSString stringWithFormat:@"dwim-log-%d", getpid()]];
    NSString *path = [dir stringByAppendingPathComponent:@"input-method.log"];
    [[NSFileManager defaultManager] removeItemAtPath:dir error:NULL];
    [[DWLog shared] configureWithPath:path maxBytes:1 << 20];

    DWCoreRig *rig = [DWCoreRig rigWithTag:@"log"];
    CHECK([rig connect]);
    DWFakeClient *client = TextEdit();
    [rig onMain:^{ [rig.core clientActivated:client]; }];
    [rig nextLine]; // active
    CHECK([rig.server sendLine:@"{\"type\":\"insert\",\"id\":1,\"text\":\"GEHEIM-eins\"}"]);
    [rig nextLine]; // inserted
    CHECK([rig.server sendLine:@"{\"type\":\"catch\",\"id\":2,\"keys\":[{\"code\":36,\"mods\":0}],\"hold_ms\":3000}"]);
    CHECK(WaitArmed(rig, YES));
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(rig.queue, ^{
        [rig.core handleKeyDownWithCode:36 modifierFlags:0 isRepeat:NO client:client];
        dispatch_semaphore_signal(done);
    });
    [rig nextLine]; // caught
    CHECK([rig.server sendLine:@"{\"type\":\"release\",\"id\":2,\"text\":\"GEHEIM-zwei\"}"]);
    CHECK(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0);
    [rig.core.link disconnect];
    [rig settle];
    [rig onMain:^{ [rig.core handleKeyDownWithCode:0 modifierFlags:0 isRepeat:NO client:client]; }];
    [[DWLog shared] flush];
    [[DWLog shared] configureWithPath:nil maxBytes:0];

    NSString *log = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    CHECK(log.length > 0);
    CHECK([log rangeOfString:@"GEHEIM"].location == NSNotFound);
    CHECK([log rangeOfString:@"com.apple.TextEdit"].location != NSNotFound); // which app, not what
    NSArray<NSString *> *events = @[@"connected", @"activate", @"insert", @"catch"];
    for (NSString *event in events) {
        BOOL found = [log rangeOfString:event options:NSCaseInsensitiveSearch].location != NSNotFound;
        DWTestCheck(found, "log names the event", __FILE__, __LINE__, found ? nil : event);
    }
    [rig.server stop];
    [[NSFileManager defaultManager] removeItemAtPath:dir error:NULL];
}

DW_TEST(log_rotates_at_its_size_cap) {
    NSString *dir = [NSTemporaryDirectory() stringByAppendingPathComponent:
                                                [NSString stringWithFormat:@"dwim-rotate-%d/deeper", getpid()]];
    NSString *path = [dir stringByAppendingPathComponent:@"input-method.log"];
    [[NSFileManager defaultManager] removeItemAtPath:[dir stringByDeletingLastPathComponent] error:NULL];
    [[DWLog shared] configureWithPath:path maxBytes:400];
    for (int i = 0; i < 40; i++) DWLogEvent(@"event number %d with some words", i);
    [[DWLog shared] flush];
    [[DWLog shared] configureWithPath:nil maxBytes:0];
    NSFileManager *files = [NSFileManager defaultManager];
    unsigned long long size = [[files attributesOfItemAtPath:path error:NULL] fileSize];
    unsigned long long oldSize = [[files attributesOfItemAtPath:[path stringByAppendingString:@".1"] error:NULL] fileSize];
    CHECK(size > 0);
    CHECK(size <= 400);
    CHECK(oldSize > 0);
    CHECK(oldSize <= 400);
    NSString *log = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    CHECK([log rangeOfString:@"event number 39 "].location != NSNotFound); // the newest is kept
    [files removeItemAtPath:[dir stringByDeletingLastPathComponent] error:NULL];
}
