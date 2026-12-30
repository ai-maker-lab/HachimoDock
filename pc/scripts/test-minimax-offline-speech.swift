// Private test helper. Input is 16 kHz mono PCM signed Int16 LE. Never use
// SFSpeechRecognizer, audio capture, asset installation, file or network APIs.
import AVFAudio
import Darwin
import Foundation
import Speech

@main
struct LocalASR {
    static func main() async {
        guard CommandLine.arguments.count == 1 || CommandLine.arguments.dropFirst() == ["--check"] else {
            exit(64)
        }
        alarm(35)
        do {
            guard SpeechTranscriber.isAvailable,
                  let locale = await SpeechTranscriber.installedLocales.first(where: {
                      $0.identifier.replacingOccurrences(of: "-", with: "_") == "zh_CN"
                  }) else { exit(69) }
            let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [],
                reportingOptions: [], attributeOptions: [])
            guard let format = await transcriber.availableCompatibleAudioFormats.first(where: {
                $0.sampleRate == 16000 && $0.channelCount == 1 && $0.commonFormat == .pcmFormatInt16
            }) else { exit(69) }
            let analyzer = SpeechAnalyzer(modules: [transcriber])
            try await analyzer.prepareToAnalyze(in: format)
            if CommandLine.arguments.count > 1 {
                await analyzer.cancelAndFinishNow()
                return
            }

            let maxBytes = 30 * 16000 * 2
            var data = Data()
            while let block = try FileHandle.standardInput.read(upToCount: 16_384), !block.isEmpty {
                guard data.count + block.count <= maxBytes else { exit(65) }
                data.append(block)
            }
            guard !data.isEmpty, data.count.isMultiple(of: 2) else { exit(65) }
            let count = AVAudioFrameCount(data.count / 2)
            guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: count),
                  let samples = buffer.int16ChannelData?[0] else { exit(70) }
            buffer.frameLength = count
            data.copyBytes(to: UnsafeMutableRawBufferPointer(start: samples, count: data.count))
            let (input, source) = AsyncStream<AnalyzerInput>.makeStream()
            source.yield(AnalyzerInput(buffer: buffer))
            source.finish()
            let output = Task {
                var result = ""
                for try await segment in transcriber.results where segment.isFinal {
                    result += String(segment.text.characters)
                }
                return result.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            guard let end = try await analyzer.analyzeSequence(input) else { exit(66) }
            try await analyzer.finalizeAndFinish(through: end)
            let text = try await output.value
            guard !text.isEmpty else { exit(66) }
            try FileHandle.standardOutput.write(contentsOf: Data(text.utf8))
        } catch {
            // Avoid printing localized diagnostics, because they may contain input.
            exit(70)
        }
    }
}
