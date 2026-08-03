import SwiftData
import SwiftUI

struct ContentView: View {
    @Environment(\.modelContext) private var modelContext
    @State private var model = AppModel()

    var body: some View {
        ZStack {
            ThemeBackground(theme: model.theme)

            Group {
                switch model.launchState {
                case .loading:
                    ProgressView("正在恢复安全会话…")
                        .padding(22)
                        .glassEffect(.regular, in: .rect(cornerRadius: 18))
                        .accessibilityIdentifier("app.loading")
                case .signedOut:
                    AuthenticationView(model: model)
                        .transition(.opacity.combined(with: .scale(scale: 0.98)))
                case .signedIn:
                    FileBrowserView(model: model)
                        .transition(.opacity)
                }
            }

            VStack {
                Spacer()
                if !model.activeTransferProgresses.isEmpty {
                    TransferProgressOverlay(transfers: model.activeTransferProgresses)
                        .padding(.bottom, 20)
                } else if let message = model.transientMessage {
                    Label(message, systemImage: "checkmark.circle.fill")
                        .foregroundStyle(.green)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                        .glassEffect(.regular, in: .capsule)
                        .padding(.bottom, 20)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.snappy, value: model.activeTransferProgresses)
            .animation(.snappy, value: model.transientMessage)
        }
        .preferredColorScheme(model.theme == .light ? .light : .dark)
        .animation(.easeInOut(duration: 0.4), value: model.launchState)
        .task {
            await model.bootstrap(modelContext: modelContext)
        }
        .alert(
            "操作未完成",
            isPresented: Binding(
                get: { model.alertMessage != nil },
                set: { if !$0 { model.alertMessage = nil } }
            )
        ) {
            Button("好", role: .cancel) {
                model.alertMessage = nil
            }
        } message: {
            Text(model.alertMessage ?? "")
        }
        .frame(minWidth: 900, minHeight: 620)
    }
}

#Preview {
    ContentView()
        .modelContainer(for: [AppPreference.self, TransferRecord.self], inMemory: true)
}
