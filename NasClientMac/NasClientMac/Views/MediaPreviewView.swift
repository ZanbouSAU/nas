import AVKit
import ImageIO
import SwiftUI

/// 使用系统 ImageIO 与 AVFoundation 预览已下载到受控临时目录的媒体。
///
/// ImageIO/SwiftUI 保留系统 HDR 图像管线；AVPlayer 在硬件和输出设备支持时自动选择
/// HEVC、Dolby Vision、Dolby Audio、AIFF、FLAC 与 QuickTime/MOV 的系统解码器。
struct MediaPreviewView: View {
    @Environment(\.dismiss) private var dismiss
    let preview: PreparedMediaPreview

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: preview.entry.systemImage)
                Text(preview.entry.name)
                    .font(.headline)
                    .lineLimit(1)
                Spacer()
                Text(preview.entry.isPreviewableImage ? "系统 HDR 图像管线" : "系统 AVFoundation 解码")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Button("关闭") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            .padding(14)
            Divider()

            if preview.entry.isPreviewableImage {
                HDRImagePreview(url: preview.localURL)
            } else {
                SystemMediaPlayer(url: preview.localURL)
            }
        }
        .frame(minWidth: 760, minHeight: 560)
    }
}

private struct HDRImagePreview: View {
    let url: URL
    @State private var image: CGImage?
    @State private var errorMessage: String?

    var body: some View {
        Group {
            if let image {
                ZoomableHDRImage(image: image)
                    .overlay(alignment: .bottomTrailing) {
                        Text("触控板捏合缩放，双指滚动查看")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .padding(8)
                            .background(.regularMaterial, in: Capsule())
                            .padding(12)
                    }
            } else if let errorMessage {
                ContentUnavailableView(
                    "无法解码图片",
                    systemImage: "photo.badge.exclamationmark",
                    description: Text(errorMessage)
                )
            } else {
                ProgressView("正在使用 ImageIO 解码…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: url) {
            do {
                image = try await Task.detached(priority: .userInitiated) {
                    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
                          let decoded = CGImageSourceCreateThumbnailAtIndex(
                              source,
                              0,
                              [
                                  kCGImageSourceCreateThumbnailFromImageAlways: true,
                                  kCGImageSourceCreateThumbnailWithTransform: true,
                                  kCGImageSourceThumbnailMaxPixelSize: 8_192,
                                  kCGImageSourceShouldCacheImmediately: true
                              ] as CFDictionary
                          ) else {
                        throw MediaPreviewError.imageDecodeFailed
                    }
                    return decoded
                }.value
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}

/// 由 AppKit 原生滚动视图提供像素尺寸、初始适配与平滑捏合缩放。
///
/// SwiftUI 的双轴 `ScrollView` 会向可调整大小的图片提出无界尺寸，导致图片按原始像素
/// 放大并裁切。这里让文档视图保持明确的像素尺寸，再由 `NSScrollView` 统一缩放。
private struct ZoomableHDRImage: NSViewRepresentable {
    let image: CGImage

    func makeNSView(context: Context) -> ImageScrollView {
        let scrollView = ImageScrollView()
        scrollView.drawsBackground = true
        scrollView.backgroundColor = .windowBackgroundColor
        scrollView.hasHorizontalScroller = true
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.allowsMagnification = true
        scrollView.minMagnification = 0.02
        scrollView.maxMagnification = 8
        scrollView.setImage(image)
        return scrollView
    }

    func updateNSView(_ scrollView: ImageScrollView, context: Context) {
        scrollView.setImage(image)
    }
}

private final class ImageScrollView: NSScrollView {
    private var displayedImage: CGImage?
    private var needsInitialFit = false

    func setImage(_ image: CGImage) {
        guard displayedImage !== image else { return }
        displayedImage = image

        let width = CGFloat(image.width)
        let height = CGFloat(image.height)
        let hostingView = NSHostingView(
            rootView: Image(decorative: image, scale: 1)
                .resizable()
                .scaledToFit()
                .allowedDynamicRange(.high)
                .frame(width: width, height: height)
        )
        hostingView.frame = NSRect(x: 0, y: 0, width: width, height: height)
        documentView = hostingView
        needsInitialFit = true
        needsLayout = true
    }

    override func layout() {
        super.layout()
        guard needsInitialFit, contentSize.width > 0, contentSize.height > 0,
              let documentView, !documentView.bounds.isEmpty else { return }
        magnify(toFit: documentView.bounds)
        needsInitialFit = false
    }
}

private struct SystemMediaPlayer: NSViewRepresentable {
    let url: URL

    func makeNSView(context: Context) -> AVPlayerView {
        let view = AVPlayerView()
        view.controlsStyle = .floating
        view.showsFullScreenToggleButton = true
        view.videoGravity = .resizeAspect
        let player = AVPlayer(url: url)
        view.player = player
        player.play()
        return view
    }

    func updateNSView(_ view: AVPlayerView, context: Context) {
        guard let asset = view.player?.currentItem?.asset as? AVURLAsset,
              asset.url != url else { return }
        let player = AVPlayer(url: url)
        view.player = player
        player.play()
    }

    static func dismantleNSView(_ view: AVPlayerView, coordinator: Void) {
        view.player?.pause()
        view.player = nil
    }
}

private enum MediaPreviewError: LocalizedError {
    case imageDecodeFailed

    var errorDescription: String? {
        "该图片格式或编码配置不受当前 macOS 系统解码器支持。"
    }
}
