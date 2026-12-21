import Foundation
import Testing
@testable import Tally

@Suite struct TallySuite {
    @Test func addsPrices() {
        #expect(total([1, 2, 3]) == 6)
    }

    @Test("Total of a single price")
    func singlePrice() {
        #expect(total([7]) == 7)
    }

    // Fails on purpose with GITIDEA_FAIL=1, skipped otherwise.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["GITIDEA_FAIL"] != nil))
    func deliberatelyFails() {
        #expect(total([1]) == 2)
    }
}

@Test func freeFunctionTest() {
    #expect(total([]) == 0)
}
