import SwiftUI

/// The starred places in rows big enough for a glove: a tap routes to one,
/// its star takes it off the list.
struct FavoritesSheet: View {
    @ObservedObject var navigation: GoogleNavigation
    /// The rider picked this one; the sheet closes itself.
    let onPick: (GoogleNavigation.Place) -> Void
    @Environment(\.dismiss) private var dismiss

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
                navigation.toggleFavorite(place)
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
