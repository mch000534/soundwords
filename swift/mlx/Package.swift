// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "QwenMLX",
    platforms: [.macOS("26.0")],
    products: [.library(name: "QwenMLX", type: .static, targets: ["QwenMLX"])],
    dependencies: [
        // `src/huggingface.rs` downloads the Metal library of the MLX release inside this version, so
        // change both together.
        .package(url: "https://github.com/ml-explore/mlx-swift", exact: "0.33.1")
    ],
    targets: [
        .target(
            name: "QwenMLX",
            dependencies: [
                .product(name: "MLX", package: "mlx-swift"),
                .product(name: "MLXFFT", package: "mlx-swift"),
            ])
    ]
)
