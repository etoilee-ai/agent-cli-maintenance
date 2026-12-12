// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "EmbeddedDemo",
    platforms: [.macOS(.v13)],
    dependencies: [.package(name: "AgentCLIMaintenance", path: "../..")],
    targets: [.executableTarget(
        name: "EmbeddedDemo",
        dependencies: [.product(name: "AgentCLIMaintenance", package: "AgentCLIMaintenance")]
    )]
)
