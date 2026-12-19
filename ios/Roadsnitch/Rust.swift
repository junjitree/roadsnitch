import CoreBluetooth
import Foundation

/// Swift side of the Rust library's C interface (roadsnitch.h): copies
/// every returned buffer into Swift memory and frees it exactly once.
enum Rust {
    /// Copy a returned buffer and free it.
    static func take(_ bytes: RsBytes) -> Data {
        defer { roadsnitch_bytes_free(bytes) }
        guard let ptr = bytes.ptr, bytes.len > 0 else { return Data() }
        return Data(bytes: ptr, count: bytes.len)
    }

    /// Copy a returned list of buffers and free it.
    static func take(_ list: RsBytesList) -> [Data] {
        defer { roadsnitch_bytes_list_free(list) }
        guard let items = list.items else { return [] }
        return (0..<list.len).map { i in
            let bytes = items[i]
            guard let ptr = bytes.ptr, bytes.len > 0 else { return Data() }
            return Data(bytes: ptr, count: bytes.len)
        }
    }

    /// The text of an error description, freed; empty if none was set.
    static func message(_ error: RsBytes) -> String {
        String(decoding: take(error), as: UTF8.self)
    }

    static func uuid(_ which: RsUuid) -> CBUUID {
        var out = [UInt8](repeating: 0, count: 16)
        guard roadsnitch_uuid(which.rawValue, &out) else {
            preconditionFailure("roadsnitch.h names a UUID the library does not")
        }
        return CBUUID(data: Data(out))
    }

    /// Call `body` with a pointer to `data`'s bytes and its length.
    static func with<T>(_ data: Data, _ body: (UnsafePointer<UInt8>?, Int) -> T) -> T {
        data.withUnsafeBytes { raw in
            body(raw.bindMemory(to: UInt8.self).baseAddress, data.count)
        }
    }
}
