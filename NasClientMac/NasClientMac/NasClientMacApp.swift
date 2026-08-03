import SwiftData
import SwiftUI

@main
struct NasClientMacApp: App {
    private let modelContainer: ModelContainer = {
        let schema = Schema([
            AppPreference.self,
            TransferRecord.self
        ])
        do {
            return try ModelContainer(
                for: schema,
                configurations: [
                    ModelConfiguration(
                        schema: schema,
                        isStoredInMemoryOnly: ProcessInfo.processInfo.arguments.contains("-ui-testing")
                    )
                ]
            )
        } catch {
            assertionFailure("持久化存储不可用，将使用临时内存存储：\(error)")
            do {
                return try ModelContainer(
                    for: schema,
                    configurations: [
                        ModelConfiguration(schema: schema, isStoredInMemoryOnly: true)
                    ]
                )
            } catch {
                fatalError("无法创建 SwiftData 容器：\(error)")
            }
        }
    }()

    var body: some Scene {
        WindowGroup {
            ContentView()
        }
        .modelContainer(modelContainer)
        .defaultSize(width: 1180, height: 760)
        .commands {
            SidebarCommands()
        }

        Settings {
            Text("服务器设置可在主窗口左下角打开。")
                .padding(28)
                .frame(width: 360)
        }
    }
}
