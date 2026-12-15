// swift-tools-version: 6.2
import PackageDescription
let package = Package(name: "Bridge", platforms: [.macOS(.v15)],
    products: [.library(name: "Bridge", type: .static, targets: ["Bridge"])],
    dependencies: [.package(url: "https://github.com/FluidInference/FluidAudio.git", revision: "e2097ea7cca9e1457c927d16e3aea97053f0e3b0", traits: [])],
    targets: [.target(name: "Bridge", dependencies: ["FluidAudio"])], swiftLanguageModes: [.v5])
