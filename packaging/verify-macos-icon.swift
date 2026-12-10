import Foundation
import ImageIO

func require(_ condition: Bool, _ message: String) {
    guard condition else {
        FileHandle.standardError.write(Data("check 2 C4: \(message)\n".utf8))
        exit(1)
    }
}

let size = 1024
let inset = 100
require(CommandLine.arguments.count == 2, "usage: swift verify-macos-icon.swift <icon-macos.png>")
let url = URL(fileURLWithPath: CommandLine.arguments[1])
guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
      let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
      image.width == size, image.height == size,
      let context = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8,
                              bytesPerRow: size * 4, space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue),
      let data = context.data
else {
    require(false, "expected a decodable 1024×1024 PNG")
    exit(1)
}
context.draw(image, in: CGRect(x: 0, y: 0, width: size, height: size))
let rgba = data.assumingMemoryBound(to: UInt8.self)
func alpha(_ x: Int, _ y: Int) -> UInt8 { rgba[(y * size + x) * 4 + 3] }

for y in 0..<size {
    for x in 0..<size where (x < inset || x >= size - inset || y < inset || y >= size - inset) {
        require(alpha(x, y) == 0, "transparent margin has a pixel at \(x),\(y)")
    }
}
for x in inset..<(size - inset) {
    require(alpha(x, size / 2) == 255 && alpha(size / 2, x) == 255, "824 px center axes must be opaque at \(x)")
}
for y in inset..<(size - inset) {
    guard let left = (inset..<(size - inset)).first(where: { alpha($0, y) == 255 }),
          let right = (inset..<(size - inset)).last(where: { alpha($0, y) == 255 })
    else {
        require(false, "row \(y) has no opaque logo pixels")
        exit(1)
    }
    for x in left...right {
        require(alpha(x, y) == 255, "non-opaque pixel inside logo body at \(x),\(y)")
    }
}
print("check 2 C4: 1024 px canvas, 824 px opaque body, transparent margins PASS")
