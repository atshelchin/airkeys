import UIKit
import XCTest
@testable import Airkeys

/// The protections airkeys.app names that only the iOS app carries out ("Private screens"):
/// the core decides which screens are private (core/app/tests/flows.rs,
/// `protection_private_screens`); these check what the app does with that.
final class ProtectionTests: XCTestCase {
    /// Third-party keyboards can log what is typed: the app refuses them, Apple's keyboard only.
    func testThirdPartyKeyboardsAreRefused() {
        let allowed = AppDelegate().application(UIApplication.shared, shouldAllowExtensionPointIdentifier: .keyboard)
        XCTAssertFalse(allowed)
    }

    /// The mark covers the app in the app switcher, and while a phrase screen is recorded or
    /// mirrored; an open wallet's other screens stay visible to a recording.
    func testTheCover() {
        XCTAssertTrue(Cover.shown(active: false, privateScreen: false, captured: false), "the app switcher")
        XCTAssertTrue(Cover.shown(active: false, privateScreen: true, captured: false), "the app switcher")
        XCTAssertTrue(Cover.shown(active: true, privateScreen: true, captured: true), "a phrase, recorded")
        XCTAssertFalse(Cover.shown(active: true, privateScreen: true, captured: false), "a phrase, on screen")
        XCTAssertFalse(Cover.shown(active: true, privateScreen: false, captured: true), "addresses, recorded")
    }

    /// The phrase field turns off everything that reads or completes from what was typed.
    func testThePhraseFieldOffersNoSuggestions() {
        let v = UITextView()
        PhraseEditor.keepPrivate(v)
        XCTAssertEqual(v.autocorrectionType, .no)
        XCTAssertEqual(v.spellCheckingType, .no)
        XCTAssertEqual(v.inlinePredictionType, .no)
        XCTAssertEqual(v.smartInsertDeleteType, .no)
        XCTAssertEqual(v.autocapitalizationType, .none)
        XCTAssertEqual(v.textContentType, .oneTimeCode)
    }
}
