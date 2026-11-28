#import <AppKit/AppKit.h>

int main(void) {
    @autoreleasepool {
        NSTask *task = [[NSTask alloc] init];
        task.executableURL = [NSBundle.mainBundle.bundleURL
            URLByAppendingPathComponent:@"Contents/Helpers/sonjoo"];
        task.arguments = @[@"desktop"];
        NSPipe *errors = [NSPipe pipe];
        task.standardError = errors;

        NSError *launchError;
        NSString *message;
        if ([task launchAndReturnError:&launchError]) {
            NSData *output = [errors.fileHandleForReading readDataToEndOfFile];
            [task waitUntilExit];
            if (task.terminationStatus == 0) {
                return EXIT_SUCCESS;
            }
            message = [[NSString alloc] initWithData:output encoding:NSUTF8StringEncoding];
        } else {
            message = launchError.localizedDescription;
        }
        message = [message stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        if (!message.length) {
            message = @"Check the Sonjoo desktop log and try again.";
        }
        fprintf(stderr, "%s\n", message.UTF8String);
        if (![NSProcessInfo.processInfo.environment[@"BROWSER"] isEqualToString:@"none"]) {
            [NSApplication.sharedApplication setActivationPolicy:NSApplicationActivationPolicyAccessory];
            NSAlert *alert = [[NSAlert alloc] init];
            alert.messageText = @"Sonjoo could not open the dashboard";
            alert.informativeText = message;
            [alert runModal];
        }
        return EXIT_FAILURE;
    }
}
