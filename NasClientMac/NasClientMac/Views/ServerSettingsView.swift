import SwiftUI

struct ServerSettingsView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    @State private var address = ""
    @State private var validationMessage: String?
    @State private var saving = false

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack {
                Image(systemName: "server.rack")
                    .font(.title)
                    .foregroundStyle(.blue)
                VStack(alignment: .leading) {
                    Text("服务器连接")
                        .font(.title2.bold())
                    Text("远程连接必须使用 HTTPS")
                        .foregroundStyle(.secondary)
                }
            }

            TextField("https://nas.example.com", text: $address)
                .textFieldStyle(.roundedBorder)
                .font(.body.monospaced())
                .accessibilityIdentifier("settings.server")

            if let validationMessage {
                Label(validationMessage, systemImage: "exclamationmark.triangle.fill")
                    .font(.callout)
                    .foregroundStyle(.orange)
            } else if let parsed = try? ServerAddress(address) {
                SecurityBadge(insecure: parsed.usesUnencryptedHTTP)
            }

            Text("允许本机、私有局域网地址使用 HTTP。公网域名和公网 IP 必须使用 HTTPS；客户端不会全局关闭 App Transport Security。")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            HStack {
                Spacer()
                Button("取消", role: .cancel) {
                    dismiss()
                }
                Button("保存并连接") {
                    save()
                }
                .buttonStyle(.glassProminent)
                .disabled(address.isEmpty || saving)
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("settings.save")
            }
        }
        .padding(28)
        .frame(width: 520)
        .onAppear { address = model.serverAddressText }
    }

    private func save() {
        do {
            _ = try ServerAddress(address)
            validationMessage = nil
        } catch {
            validationMessage = error.localizedDescription
            return
        }
        saving = true
        Task {
            do {
                try await model.applyServerAddress(address)
                dismiss()
            } catch {
                validationMessage = error.localizedDescription
            }
            saving = false
        }
    }
}

struct ChangeEmailView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    @State private var newEmail = ""
    @State private var currentPassword = ""
    @State private var verificationCode = ""
    @State private var challenge: ChallengeResponse?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack {
                Image(systemName: "envelope.badge.shield.half.filled")
                    .font(.title)
                    .foregroundStyle(.blue)
                VStack(alignment: .leading) {
                    Text("修改登录邮箱")
                        .font(.title2.bold())
                    Text("验证码将发送到新邮箱；成功后其他设备会退出登录")
                        .foregroundStyle(.secondary)
                }
            }

            LabeledContent("当前邮箱", value: model.sessionEmail)

            TextField("新邮箱", text: $newEmail)
                .textContentType(.emailAddress)
                .textFieldStyle(.roundedBorder)
                .disabled(challenge != nil)
                .accessibilityIdentifier("emailChange.email")

            if challenge == nil {
                SecureField("当前密码", text: $currentPassword)
                    .textContentType(.password)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("emailChange.password")
            } else {
                TextField("6 位邮箱验证码", text: $verificationCode)
                    .textContentType(.oneTimeCode)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("emailChange.code")
                    .onChange(of: verificationCode) { _, value in
                        verificationCode = asciiVerificationCode(value)
                    }
            }

            HStack {
                if challenge != nil {
                    Button("更换邮箱") {
                        challenge = nil
                        verificationCode = ""
                    }
                }
                Spacer()
                Button("取消", role: .cancel) { dismiss() }
                Button(challenge == nil ? "发送验证码" : "确认修改") {
                    submit()
                }
                .buttonStyle(.glassProminent)
                .disabled(!canSubmit || busy)
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("emailChange.submit")
            }
        }
        .padding(28)
        .frame(width: 520)
    }

    private var canSubmit: Bool {
        let email = newEmail.trimmingCharacters(in: .whitespacesAndNewlines)
        guard email.contains("@"), email.count <= 254 else { return false }
        if challenge == nil {
            return (8...72).contains(currentPassword.utf8.count)
        }
        return verificationCode.count == 6
            && verificationCode.allSatisfy(\.isNumber)
    }

    private func submit() {
        busy = true
        Task {
            defer { busy = false }
            if let challenge {
                if await model.changeEmail(
                    challengeId: challenge.challengeId,
                    code: verificationCode
                ) {
                    currentPassword = ""
                    verificationCode = ""
                    dismiss()
                }
            } else if let issued = await model.requestEmailChange(
                newEmail: newEmail,
                currentPassword: currentPassword
            ) {
                challenge = issued
                currentPassword = ""
            }
        }
    }
}

private func asciiVerificationCode(_ value: String) -> String {
    let digits = value.utf8.filter { (48...57).contains($0) }.prefix(6)
    return String(decoding: digits, as: UTF8.self)
}
