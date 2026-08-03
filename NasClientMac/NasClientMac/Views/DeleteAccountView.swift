import SwiftUI

struct DeleteAccountView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    @State private var password = ""
    @State private var confirmation = ""
    @State private var deleting = false

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Label("永久删除账户", systemImage: "exclamationmark.triangle.fill")
                .font(.title2.bold())
                .foregroundStyle(.red)

            Text("账户、所有登录会话以及服务端存储的全部文件将立即永久删除，无法恢复。")

            SecureField("当前密码", text: $password)
                .textFieldStyle(.roundedBorder)

            TextField("输入当前邮箱以确认", text: $confirmation)
                .textFieldStyle(.roundedBorder)
            Text(model.sessionEmail)
                .font(.caption)
                .foregroundStyle(.secondary)

            HStack {
                Spacer()
                Button("取消", role: .cancel) { dismiss() }
                    .disabled(deleting)
                Button(deleting ? "正在删除…" : "永久删除", role: .destructive) {
                    deleting = true
                    Task {
                        if await model.deleteAccount(currentPassword: password) {
                            dismiss()
                        } else {
                            deleting = false
                        }
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled(
                    deleting || password.isEmpty || confirmation != model.sessionEmail
                )
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(26)
        .frame(width: 480)
        .interactiveDismissDisabled(deleting)
    }
}
