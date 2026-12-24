import SwiftUI

extension Color {
    static let kopiBlue = Color(red: 0.08, green: 0.20, blue: 0.48)
    static let kopiYellow = Color(red: 1.00, green: 0.79, blue: 0.20)
    static let kopiPaper = Color(red: 0.96, green: 0.97, blue: 1.00)
}

struct Drink: Identifiable {
    let name: String
    let price: Int
    let icon: String
    var id: String { name }
}

let menuDrinks = [
    Drink(name: "Espresso", price: 18000, icon: "cup.and.saucer.fill"),
    Drink(name: "Americano", price: 22000, icon: "cup.and.saucer.fill"),
    Drink(name: "Latte", price: 28000, icon: "cup.and.saucer.fill"),
    Drink(name: "Cappuccino", price: 28000, icon: "cup.and.saucer.fill"),
    Drink(name: "Kopi Susu", price: 24000, icon: "drop.fill"),
    Drink(name: "Mocha", price: 32000, icon: "flame.fill"),
    Drink(name: "Iced Tea", price: 15000, icon: "snowflake"),
    Drink(name: "Matcha Latte", price: 30000, icon: "leaf.fill"),
]

func rupiah(_ value: Int) -> String {
    let f = NumberFormatter()
    f.numberStyle = .decimal
    f.groupingSeparator = "."
    return "Rp " + (f.string(from: NSNumber(value: value)) ?? "\(value)")
}

final class Order: ObservableObject {
    @Published var counts: [String: Int] = [:]
    @Published var names: [String] = []
    @Published var finished: String?
    private var number = 1

    var cups: Int { counts.values.reduce(0, +) }
    var total: Int { menuDrinks.reduce(0) { $0 + $1.price * (counts[$1.name] ?? 0) } }

    func add(_ name: String) {
        finished = nil
        if counts[name] == nil { names.append(name) }
        counts[name] = min((counts[name] ?? 0) + 1, 99)
    }
    func remove(_ name: String) {
        guard let n = counts[name] else { return }
        if n > 1 { counts[name] = n - 1 } else {
            counts[name] = nil
            names.removeAll { $0 == name }
        }
    }
    func clear() { counts = [:]; names = [] }
    func finish() {
        guard cups > 0 else { return }
        finished = "Order #\(number) done: \(rupiah(total))"
        number += 1
        clear()
    }
}

struct DrinkCard: View {
    let drink: Drink
    let count: Int
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: drink.icon)
                    .font(.system(size: 20))
                    .foregroundColor(.kopiBlue)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(Color.kopiYellow))
                VStack(alignment: .leading, spacing: 4) {
                    Text(drink.name).font(.system(size: 16, weight: .semibold)).foregroundColor(.kopiBlue)
                    Text(rupiah(drink.price)).font(.system(size: 13)).foregroundColor(.secondary)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(RoundedRectangle(cornerRadius: 18).fill(Color.white))
            .overlay(RoundedRectangle(cornerRadius: 18)
                .stroke(hover || count > 0 ? Color.kopiBlue : Color.kopiBlue.opacity(0.12), lineWidth: 2))
            .overlay(alignment: .topTrailing) {
                if count > 0 {
                    Text("\(count)").font(.system(size: 13, weight: .bold)).foregroundColor(.white)
                        .frame(width: 28, height: 28).background(Circle().fill(Color.kopiBlue)).padding(8)
                }
            }
            .contentShape(Rectangle())
            .shadow(color: .kopiBlue.opacity(hover ? 0.18 : 0.06), radius: hover ? 10 : 5, y: 3)
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .accessibilityLabel("Add \(drink.name)")
    }
}

struct ContentView: View {
    @StateObject private var order = Order()
    let columns = Array(repeating: GridItem(.flexible(), spacing: 16), count: 2)

    var body: some View {
        HStack(spacing: 0) {
            menuSide
            orderSide.frame(width: 320)
        }
        .frame(minWidth: 820, minHeight: 620)
        .preferredColorScheme(.light)
    }

    var menuSide: some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Kopi Joki").font(.system(size: 34, weight: .heavy, design: .rounded)).foregroundColor(.kopiYellow)
                Text("Tap a drink to add it to the order").foregroundColor(.white.opacity(0.85))
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 18).fill(Color.kopiBlue))

            VStack(spacing: 16) {
                ForEach(0..<4, id: \.self) { row in
                    HStack(spacing: 16) {
                        ForEach(menuDrinks[(row * 2)..<(row * 2 + 2)]) { d in
                            DrinkCard(drink: d, count: order.counts[d.name] ?? 0) { order.add(d.name) }
                        }
                    }
                }
            }
        }
        .padding(24)
        .background(Color.kopiPaper)
    }

    var orderSide: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Your order").font(.system(size: 22, weight: .bold, design: .rounded))
                Spacer()
                if order.cups > 0 {
                    Button("Clear") { order.clear() }.buttonStyle(.plain).foregroundColor(.kopiYellow)
                }
            }
            if order.names.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: order.finished == nil ? "cup.and.saucer" : "checkmark.circle.fill")
                        .font(.system(size: 40)).foregroundColor(.kopiYellow)
                    Text(order.finished ?? "No drinks yet").font(.headline)
                    Text(order.finished == nil ? "Pick one from the menu." : "Ready for the next customer.")
                        .foregroundColor(.white.opacity(0.7))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 10) {
                        ForEach(order.names, id: \.self) { line($0) }
                    }
                }
            }
            Divider().overlay(Color.white.opacity(0.3))
            HStack(alignment: .firstTextBaseline) {
                Text(order.cups == 1 ? "Total (1 drink)" : "Total (\(order.cups) drinks)")
                Spacer()
                Text(rupiah(order.total)).font(.system(size: 26, weight: .heavy, design: .rounded))
                    .foregroundColor(.kopiYellow).lineLimit(1).minimumScaleFactor(0.6)
            }
            Button(action: order.finish) {
                Text("Finish order").font(.system(size: 17, weight: .bold)).foregroundColor(.kopiBlue)
                    .frame(maxWidth: .infinity).padding(.vertical, 14)
                    .background(RoundedRectangle(cornerRadius: 14).fill(Color.kopiYellow))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.return, modifiers: .command)
            .disabled(order.cups == 0)
            .opacity(order.cups == 0 ? 0.4 : 1)
        }
        .foregroundColor(.white)
        .padding(24)
        .background(Color.kopiBlue)
    }

    func line(_ name: String) -> some View {
        let count = order.counts[name] ?? 0
        let price = menuDrinks.first { $0.name == name }?.price ?? 0
        return HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.system(size: 14, weight: .semibold))
                Text(rupiah(price * count)).font(.system(size: 12)).foregroundColor(.white.opacity(0.7))
            }
            Spacer()
            step("minus", "Remove one \(name)") { order.remove(name) }
            Text("\(count)").font(.system(size: 15, weight: .bold)).frame(width: 24)
            step("plus", "Add one more \(name)") { order.add(name) }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.white.opacity(0.1)))
    }

    func step(_ icon: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 12, weight: .bold)).foregroundColor(.kopiBlue)
                .frame(width: 26, height: 26).background(Circle().fill(Color.kopiYellow))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

@main
struct KopiJokiApp: App {
    var body: some Scene {
        WindowGroup("Kopi Joki") { ContentView() }
    }
}
