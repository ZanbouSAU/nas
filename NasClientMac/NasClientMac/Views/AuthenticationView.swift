import SwiftUI

struct AuthenticationView: View {
    private enum Mode {
        case login
        case register
        case passwordReset
    }

    @Bindable var model: AppModel
    @State private var mode: Mode = .login
    @State private var email = ""
    @State private var password = ""
    @State private var confirmation = ""
    @State private var fullName = ""
    @State private var verificationCode = ""
    @State private var challenge: ChallengeResponse?
    @State private var submitting = false
    @State private var sendingCode = false
    @State private var resendAvailableAt = Date.distantPast
    @State private var now = Date()
    @State private var showingSettings = false

    var body: some View {
        VStack(spacing: 24) {
            topBar
            Spacer(minLength: 8)
            authenticationCard
            Text(model.serverAddressText)
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
            Spacer()
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .sheet(isPresented: $showingSettings) {
            ServerSettingsView(model: model)
        }
        .task {
            while !Task.isCancelled {
                now = Date()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    private var topBar: some View {
        HStack {
            SecurityBadge(insecure: model.usesUnencryptedHTTP)
            Spacer()
            Button {
                showingSettings = true
            } label: {
                Label("服务器设置", systemImage: "server.rack")
            }
            .buttonStyle(.glass)
            ThemeToggleButton(model: model)
        }
    }

    private var authenticationCard: some View {
        VStack(spacing: 18) {
            Image(systemName: cardIcon)
                .font(.system(size: 48, weight: .medium))
                .symbolRenderingMode(.palette)
                .foregroundStyle(.white, model.theme == .light ? .blue : .purple)
                .contentTransition(.symbolEffect(.replace))

            VStack(spacing: 6) {
                Text(cardTitle)
                    .font(.largeTitle.bold())
                    .accessibilityLabel(cardTitle)
                    .accessibilityIdentifier("auth.title")
                Text(cardSubtitle)
                    .foregroundStyle(.secondary)
            }

            fields
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: 360)

            Button(action: submit) {
                HStack {
                    if submitting {
                        ProgressView()
                            .controlSize(.small)
                    }
                    Text(submitTitle)
                        .frame(minWidth: 150)
                }
            }
            .buttonStyle(.glassProminent)
            .controlSize(.large)
            .disabled(!canSubmit || submitting || sendingCode)
            .keyboardShortcut(.defaultAction)
            .accessibilityIdentifier("auth.submit")

            modeButtons
        }
        .padding(36)
        .frame(maxWidth: 500)
        .glassEffect(.regular, in: .rect(cornerRadius: 28))
    }

    @ViewBuilder
    private var fields: some View {
        VStack(spacing: 12) {
            TextField("邮箱", text: $email)
                .textContentType(.emailAddress)
                .disabled(challenge != nil)
                .accessibilityIdentifier("auth.email")

            if mode == .register {
                TextField("姓名（可选）", text: $fullName)
                    .textContentType(.name)
                    .accessibilityIdentifier("auth.name")
            }

            if mode == .login, challenge == nil {
                SecureField("密码", text: $password)
                    .textContentType(.password)
                    .accessibilityIdentifier("auth.password")
            }

            if mode == .register || (mode == .passwordReset && challenge != nil) {
                SecureField(mode == .register ? "密码" : "新密码", text: $password)
                    .textContentType(.newPassword)
                    .accessibilityIdentifier("auth.password")
                SecureField("确认密码", text: $confirmation)
                    .textContentType(.newPassword)
                    .accessibilityIdentifier("auth.confirmation")
            }

            if mode == .register {
                verificationField(sendAction: requestRegistrationCode)
            } else if mode == .passwordReset, challenge != nil {
                verificationField(sendAction: requestPasswordResetCode)
            } else if mode == .login, challenge != nil {
                verificationField(sendAction: nil)
            }
        }
    }

    private func verificationField(sendAction: (() -> Void)?) -> some View {
        HStack {
            TextField("6 位邮箱验证码", text: $verificationCode)
                .textContentType(.oneTimeCode)
                .accessibilityIdentifier("auth.verificationCode")
                .onChange(of: verificationCode) { _, value in
                    verificationCode = asciiVerificationCode(value)
                }

            if let sendAction {
                Button(codeButtonTitle, action: sendAction)
                    .disabled(!canRequestCode || sendingCode)
                    .accessibilityIdentifier("auth.sendCode")
            }
        }
    }

    @ViewBuilder
    private var modeButtons: some View {
        switch mode {
        case .login:
            if challenge == nil {
                HStack(spacing: 18) {
                    Button("没有账户？注册") { switchMode(.register) }
                        .accessibilityIdentifier("auth.registerMode")
                    Button("忘记密码？") { switchMode(.passwordReset) }
                        .accessibilityIdentifier("auth.resetMode")
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
            } else {
                Button("返回并重新登录") { resetChallenge(clearEmail: false) }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
            }
        case .register:
            Button("已有账户？登录") { switchMode(.login) }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("auth.mode")
        case .passwordReset:
            Button("返回登录") { switchMode(.login) }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("auth.loginMode")
        }
    }

    private var cardIcon: String {
        return switch mode {
        case .login: "person.badge.key.fill"
        case .register: "person.crop.circle.badge.plus"
        case .passwordReset: "lock.rotation"
        }
    }

    private var cardTitle: String {
        switch mode {
        case .login: "Nas Client"
        case .register: "创建账户"
        case .passwordReset: "重置密码"
        }
    }

    private var cardSubtitle: String {
        if mode == .login, challenge != nil {
            return "验证码已发送至 \(maskedEmail)"
        }
        return switch mode {
        case .login: "密码验证后还需邮箱验证码"
        case .register: "验证邮箱后创建安全的个人空间"
        case .passwordReset: "使用邮箱验证码设置新密码"
        }
    }

    private var submitTitle: String {
        switch mode {
        case .login:
            challenge == nil ? "发送登录验证码" : "验证并登录"
        case .register:
            "验证并创建账户"
        case .passwordReset:
            challenge == nil ? "发送重置验证码" : "重置密码"
        }
    }

    private var canSubmit: Bool {
        guard isValidEmail else { return false }
        switch mode {
        case .login:
            return challenge == nil ? isValidPassword : isValidCode
        case .register:
            return challenge != nil
                && isValidPassword
                && password == confirmation
                && fullName.count <= 50
                && isValidCode
        case .passwordReset:
            return challenge == nil
                || (isValidPassword && password == confirmation && isValidCode)
        }
    }

    private var canRequestCode: Bool {
        isValidEmail && now >= resendAvailableAt
    }

    private var codeButtonTitle: String {
        guard now < resendAvailableAt else {
            return challenge == nil ? "发送验证码" : "重新发送"
        }
        return "\(max(1, Int(resendAvailableAt.timeIntervalSince(now)))) 秒"
    }

    private var isValidEmail: Bool {
        let value = email.trimmingCharacters(in: .whitespacesAndNewlines)
        return value.contains("@") && value.count <= 254
    }

    private var isValidPassword: Bool {
        (8...72).contains(password.utf8.count)
    }

    private var isValidCode: Bool {
        verificationCode.count == 6 && verificationCode.allSatisfy(\.isNumber)
    }

    private var maskedEmail: String {
        let parts = email.split(separator: "@", maxSplits: 1).map(String.init)
        guard parts.count == 2, let first = parts[0].first else { return email }
        return "\(first)***@\(parts[1])"
    }

    private func submit() {
        submitting = true
        Task {
            defer { submitting = false }
            switch mode {
            case .login:
                if let challenge {
                    if await model.verifyLogin(
                        challengeId: challenge.challengeId,
                        code: verificationCode
                    ) {
                        clearSecrets()
                    }
                } else if let issued = await model.beginLogin(email: email, password: password) {
                    apply(issued)
                    password = ""
                }
            case .register:
                guard let challenge else { return }
                if await model.register(
                    email: email,
                    password: password,
                    confirmation: confirmation,
                    fullName: fullName,
                    challengeId: challenge.challengeId,
                    code: verificationCode
                ) {
                    clearSecrets()
                }
            case .passwordReset:
                guard let challenge else {
                    requestPasswordResetCode()
                    return
                }
                if await model.resetPassword(
                    challengeId: challenge.challengeId,
                    code: verificationCode,
                    password: password,
                    confirmation: confirmation
                ) {
                    switchMode(.login)
                }
            }
        }
    }

    private func requestRegistrationCode() {
        sendingCode = true
        Task {
            if let issued = await model.requestRegistrationCode(email: email) {
                apply(issued)
            }
            sendingCode = false
        }
    }

    private func requestPasswordResetCode() {
        sendingCode = true
        Task {
            if let issued = await model.requestPasswordResetCode(email: email) {
                apply(issued)
            }
            sendingCode = false
        }
    }

    private func apply(_ issued: ChallengeResponse) {
        challenge = issued
        verificationCode = ""
        resendAvailableAt = Date().addingTimeInterval(
            TimeInterval(issued.resendAfterSeconds)
        )
    }

    private func switchMode(_ newMode: Mode) {
        withAnimation(.snappy(duration: 0.35)) {
            mode = newMode
            email = ""
            fullName = ""
            resetChallenge(clearEmail: false)
        }
    }

    private func resetChallenge(clearEmail: Bool) {
        challenge = nil
        verificationCode = ""
        resendAvailableAt = .distantPast
        clearSecrets()
        if clearEmail {
            email = ""
        }
    }

    private func clearSecrets() {
        password = ""
        confirmation = ""
        verificationCode = ""
    }
}

private func asciiVerificationCode(_ value: String) -> String {
    let digits = value.utf8.filter { (48...57).contains($0) }.prefix(6)
    return String(decoding: digits, as: UTF8.self)
}
