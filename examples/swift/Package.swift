// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "MaintenanceDemo",
    platforms: [.macOS(.v13)],
    dependencies: [.package(name: "AgentCLIMaintenance", path: "../..")],
    targets: [.executableTarget(
        name: "MaintenanceDemo",
        dependencies: [
            .product(name: "AgentCLIMaintenance", package: "AgentCLIMaintenance"),
            .product(name: "AgentCLIDiscovery", package: "AgentCLIMaintenance")
        ],
        path: ".", exclude: ["README.md"]
    )]
)
