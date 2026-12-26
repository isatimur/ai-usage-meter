import Foundation

enum CacheFact {
    static let coffeePrice = 4.0

    static func line(saved: Double?, incomplete: Bool, period: String) -> String? {
        guard let saved, saved >= 0.01 else { return nil }
        let bound = incomplete ? "at least " : "about "
        return "Prompt cache saved you \(bound)\(Format.cost(saved)) \(period)\(coffees(saved))"
    }

    private static func coffees(_ saved: Double) -> String {
        let n = Int(saved / coffeePrice)
        switch n {
        case 0: return ""
        case 1: return ". That is a coffee ☕"
        default: return ". That is \(n) coffees ☕"
        }
    }
}
