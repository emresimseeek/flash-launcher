import Testing

/// The busy-Mac verdict needs no app and no load, so it runs everywhere; the load run itself only
/// runs from its recipe.
@Suite struct LoadBudgetTests {
    @Test func aPhaseInsideTheBudgetPasses() {
        #expect(LoadBudget.miss(phase: "cpu", warm: Array(repeating: 40, count: 19) + [55]) == nil)
        #expect(
            LoadBudget.miss(phase: "cpu", warm: Array(repeating: 50, count: 19) + [60]) == nil,
            "both limits are inclusive")
    }

    @Test func aSlowMedianFails() {
        let miss = LoadBudget.miss(phase: "memory", warm: Array(repeating: 51, count: 20))
        #expect(miss?.contains("memory") == true)
        #expect(miss?.contains("median") == true)
    }

    @Test func aSlowTailFailsEvenWithAGoodMedian() {
        // 2 of 20 over 60 ms puts the nearest-rank p95 (the 19th value) over the limit.
        let miss = LoadBudget.miss(phase: "disk", warm: Array(repeating: 35, count: 18) + [61, 70])
        #expect(miss?.contains("p95") == true)
        #expect(
            LoadBudget.miss(phase: "disk", warm: Array(repeating: 35, count: 19) + [200]) == nil,
            "one outlier is the 5 %")
    }

    @Test func noWarmShowsIsAMissNotAPass() {
        #expect(LoadBudget.miss(phase: "idle", warm: []) != nil)
    }
}
