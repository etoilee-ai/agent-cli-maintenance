import AgentCLIMaintenance
import Foundation
import Testing

@Test func diagnosticsDecodeWithAndWithoutSecurityStatus() throws {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    let error = Data("""
    {"error":"failed","detail":"fixture","category":"execution","stage":"verify",
     "desktop_diagnostic":{"target":"native","stage":"signature_validation","os_status":-67061}}
    """.utf8)
    let response = try decoder.decode(ErrorResponse.self, from: error)
    #expect(response.desktopDiagnostic?.stage == .signatureValidation)
    #expect(response.desktopDiagnostic?.osStatus == -67061)
    let entry = Data("""
    {"kind":"native","publisher":null,"maintenance":null,"diagnostic":{"target":"native","stage":"metadata"}}
    """.utf8)
    let desktop = try decoder.decode(DesktopEntry.self, from: entry)
    #expect(desktop.diagnostic?.target == .native)
    #expect(desktop.diagnostic?.osStatus == nil)
    let legacy = try decoder.decode(DesktopEntry.self, from: Data(#"{"kind":"native","publisher":null,"maintenance":null}"#.utf8))
    #expect(legacy.diagnostic == nil)
}
