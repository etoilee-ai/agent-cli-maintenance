// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "AgentCLIMaintenance",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "AgentCLIMaintenance", targets: ["AgentCLIMaintenance"]),
        .library(name: "AgentCLIDiscovery", targets: ["AgentCLIDiscovery"]),
    ],
    targets: [
        .target(name: "AgentCLIMaintenance"),
        .target(name: "AgentCLIDiscovery"),
        .testTarget(name: "AgentCLIDiscoveryTests", dependencies: ["AgentCLIDiscovery", "AgentCLIMaintenance"]),
        .testTarget(name: "AgentCLIMaintenanceTests", dependencies: ["AgentCLIMaintenance"])
    ]
)
