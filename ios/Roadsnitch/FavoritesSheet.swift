import SwiftUI

/// The starred places in rows big enough for a glove: a tap routes to one,
/// its star takes it off the list, once the rider has said so.
struct FavoritesSheet: View {
    @ObservedObject var navigation: GoogleNavigation
    /// The rider picked this one; the sheet closes itself.
    let onPick: (GoogleNavigation.Place) -> Void
    @Environment(\.dismiss) private var dismiss
    /// The place whose star was tapped, until the rider confirms or not.
    @State private var removing: GoogleNavigation.Place?

    /// A row's height, and the side of its star.
    private static let row: CGFloat = 72

    var body: some View {
        NavigationStack {
            Group {
                if navigation.favorites.isEmpty {
                    ContentUnavailableView(
                        "No favorites yet", systemImage: "star",
                        description: Text("Pick a place on the map and tap its star."))
                } else {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(navigation.favorites) { place in
                                row(place)
                                Divider()
                            }
                        }
                    }
                }
            }
            .background(Theme.background)
            .navigationTitle("Favorites")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.font(.title3.weight(.semibold))
                }
            }
        }
        .removesFavorite($removing, from: navigation)
        .themed()
    }

    private func row(_ place: GoogleNavigation.Place) -> some View {
        HStack(spacing: 0) {
            Button {
                onPick(place)
                dismiss()
            } label: {
                Text(place.name).font(.title3).lineLimit(1)
                    .frame(maxWidth: .infinity, minHeight: Self.row, alignment: .leading)
                    .padding(.leading, 20)
                    .contentShape(Rectangle())
            }
            .foregroundStyle(.primary)
            Button {
                removing = place
            } label: {
                Image(systemName: "star.fill").font(.title2)
                    .frame(width: Self.row, height: Self.row)
                    .contentShape(Rectangle())
            }
            .foregroundStyle(Theme.yellow)
            .accessibilityLabel("Remove from favorites")
        }
    }
}

extension View {
    /// Asks before `place` loses its star: one stray tap of a glove must
    /// not lose a saved place. Adding one needs no asking.
    func removesFavorite(_ place: Binding<GoogleNavigation.Place?>, from navigation: GoogleNavigation) -> some View {
        confirmationDialog(
            "Remove \(place.wrappedValue?.name ?? "this place") from favorites?",
            isPresented: Binding(get: { place.wrappedValue != nil }, set: { if !$0 { place.wrappedValue = nil } }),
            titleVisibility: .visible, presenting: place.wrappedValue
        ) { place in
            Button("Remove", role: .destructive) { navigation.toggleFavorite(place) }
            Button("Keep", role: .cancel) {}
        }
    }
}
