// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "AgentCLIMaintenance",
    platforms: [.macOS(.v13)],
    products: [.library(name: "AgentCLIMaintenance", targets: ["AgentCLIMaintenance"])],
    targets: [
        .target(name: "AgentCLIMaintenance"),
        .testTarget(name: "AgentCLIMaintenanceTests", dependencies: ["AgentCLIMaintenance"])
    ]
)
