// Reading aloud (`read-aloud`): the app's one loaded voice with its sound (`VoiceRoom`) and a book read by it
// (`ReadAloud`). The core makes the sound sentence by sentence and says which one is heard (`forzac.h`); this file gives
// the sound to the audio device, the system's media controls and the player (`ReadAloudBar.swift`).

import AppKit
import AVFoundation
import MediaPlayer

/// The voice, loaded while somebody listens and 3 minutes after, and the audio engine, which runs only while it speaks.
final class VoiceRoom {
    static let shared = VoiceRoom()
    /// The folder that holds the voices, beside the reading state.
    static var folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Forzac/voices").path

    private var speaker: OpaquePointer?
    private var voice: UInt32 = 0
    private var output: OpaquePointer?
    private var engine: AVAudioEngine?
    private let readers = NSHashTable<ReadAloud>.weakObjects()
    private var unloading: Timer?
    private var silence: Timer?

    private init() {
        // The output device went away or changed: the engine has stopped itself. Reading pauses, never going on in the
        // speakers by itself.
        NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: nil, queue: .main) { [weak self] note in
            guard let self, let engine = self.engine, note.object as? AVAudioEngine === engine, !engine.isRunning else { return }
            self.readers.allObjects.forEach { $0.pause() }
            self.stopSound()
        }
    }

    /// The loaded (or loading) voice for `reader`, which hears its news until `leave`.
    func enter(_ reader: ReadAloud, voice: UInt32) -> OpaquePointer {
        unloading?.invalidate()
        readers.add(reader)
        if let speaker, self.voice == voice, forzac_speaker_rate(speaker) >= 0 { return speaker }
        unload()
        self.voice = voice
        // From the voice's and the audio device's threads.
        let s = forzac_speaker_open(voice, VoiceRoom.folder, { _ in DispatchQueue.main.async { VoiceRoom.shared.changed() } }, nil)!
        speaker = s
        return s
    }

    func leave(_ reader: ReadAloud) {
        readers.remove(reader)
        changed()
        guard readers.allObjects.isEmpty, speaker != nil else { return }
        unloading?.invalidate()
        unloading = Timer.scheduledTimer(withTimeInterval: 180, repeats: false) { [weak self] _ in self?.unload() }
    }

    /// Lets the voice go: about 300 MB.
    func unload() {
        unloading?.invalidate()
        stopSound()
        if let output { forzac_output_free(output) }
        output = nil
        if let speaker { forzac_speaker_close(speaker) }
        speaker = nil
    }

    /// Every book read by `voice` stops (it is being deleted).
    func dismiss(voice: UInt32) {
        readers.allObjects.filter { $0.voice == voice }.forEach { $0.onClose?() }
        if self.voice == voice { unload() }
    }

    /// The voice has news: the readers follow it, the engine runs while one of them plays.
    func changed() {
        readers.allObjects.forEach { $0.follow() }
        guard readers.allObjects.contains(where: { $0.playing }) else {
            // The last sound is still on its way to the device.
            if engine != nil, silence == nil {
                silence = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in self?.stopSound() }
            }
            return
        }
        silence?.invalidate()
        silence = nil
        startSound()
    }

    private func startSound() {
        guard engine == nil, let speaker else { return }
        let rate = forzac_speaker_rate(speaker)
        guard rate > 0, let format = AVAudioFormat(standardFormatWithSampleRate: Double(rate), channels: 1) else { return }
        let sound = output ?? forzac_speaker_output(speaker)!
        output = sound
        let node = AVAudioSourceNode(format: format) { _, _, count, list in
            let buffers = UnsafeMutableAudioBufferListPointer(list)
            if let data = buffers[0].mData { forzac_output_pull(sound, data.assumingMemoryBound(to: Float.self), count) }
            return noErr
        }
        let e = AVAudioEngine()
        e.attach(node)
        e.connect(node, to: e.mainMixerNode, format: format)
        do {
            try e.start()
            engine = e
        } catch {
            fputs("no sound: \(error.localizedDescription)\n", stderr)
            readers.allObjects.forEach { $0.pause() }
        }
    }

    /// Stopped, the engine uses no CPU and holds no device; it is made anew for the device there is next time.
    private func stopSound() {
        silence?.invalidate()
        silence = nil
        engine?.stop()
        engine = nil
    }
}

/// A book read aloud in its window, from the press on "Read aloud" to the player's closing.
final class ReadAloud {
    enum Phase: Equatable {
        case downloading(UInt64), failed
        /// The voice is being read from the disk; it did not load.
        case preparing, broken
        case ready
    }

    let voice: UInt32
    private(set) var phase = Phase.preparing
    /// The sentence heard, or to be heard when playing goes on.
    private(set) var sentence: LocRange?
    private let book: OpaquePointer
    private var reader: OpaquePointer?
    private var download: OpaquePointer?
    private var polling: Timer?
    private let from: ForzacLocator, to: ForzacLocator?, resume: ForzacLocator?
    private var state: ForzacReading?
    private(set) var rate: Float
    private var said = ""

    /// Another sentence is read.
    var onSentence: (() -> Void)?
    /// The phase, the sound, the speed or the timer changed.
    var onChange: (() -> Void)?
    /// Reading ends: the voice is being deleted, or nothing is left to read.
    var onClose: (() -> Void)?

    var playing: Bool { state?.playing ?? false }
    /// Minutes, 0 off, −1 to the end of the chapter; the minutes left.
    var timer: (set: Int32, left: UInt32) { (state?.timer ?? 0, state?.minutes_left ?? 0) }

    /// `book` from `forzac_book`, released here; reads from the page `[from, to)`, or from `resume` when it is there.
    init(book: OpaquePointer, voice: UInt32, from: ForzacLocator, to: ForzacLocator, resume: ForzacLocator?, rate: Float) {
        (self.book, self.voice, self.from, self.to, self.resume, self.rate) = (book, voice, from, to, resume, rate)
    }

    /// Downloads the voice when it is not there, loads it and reads.
    func start() {
        if forzac_voice_downloaded(voice, VoiceRoom.folder) { return prepare() }
        download = forzac_voice_download(voice, VoiceRoom.folder)
        phase = .downloading(0)
        polling = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in self?.poll() }
        onChange?()
    }

    private func poll() {
        guard let download else { return }
        let now = forzac_voice_download_state(download)
        if now.state == 0 {
            if phase != .downloading(now.bytes) {
                phase = .downloading(now.bytes)
                onChange?()
            }
            return
        }
        dropDownload()
        if now.state == 1 { return prepare() }
        fputs("the voice did not download: \([2: "no connection", 3: "the disk cannot be written", 4: "a damaged file"][now.state] ?? "")\n", stderr)
        phase = .failed
        onChange?()
    }

    private func dropDownload() {
        polling?.invalidate()
        polling = nil
        if let download { forzac_voice_download_free(download) }
        download = nil
    }

    private func prepare() {
        phase = .preparing
        onChange?()
        if let reader { forzac_reader_free(reader) }
        reader = nil
        let speaker = VoiceRoom.shared.enter(self, voice: voice)
        let place = [to, resume].map { at in at.map { [$0] } ?? [] }
        // An empty list's address is not null: said so to the core.
        reader = place[0].withUnsafeBufferPointer { to in
            place[1].withUnsafeBufferPointer { resume in
                forzac_reader_new(speaker, book, from, to.isEmpty ? nil : to.baseAddress, resume.isEmpty ? nil : resume.baseAddress, rate)
            }
        }
        guard let reader else { onClose?(); return }
        read()
        onSentence?()
        forzac_reader_play(reader)
        MediaKeys.take(self)
        VoiceRoom.shared.changed()
    }

    /// Stops reading; nothing is called after it.
    func close() {
        (onSentence, onChange, onClose) = (nil, nil, nil)
        dropDownload()
        MediaKeys.drop(self)
        if let reader { forzac_reader_free(reader) }
        reader = nil
        state = nil
        VoiceRoom.shared.leave(self)
    }

    deinit { forzac_book_release(book) }

    /// Follows the voice after its news.
    fileprivate func follow() {
        guard let reader else { return }
        let moved = forzac_reader_update(reader)
        read()
        if moved { onSentence?() }
        onChange?()
        MediaKeys.update(self)
    }

    private func read() {
        guard let reader else { return }
        let s = forzac_reader_state(reader)
        state = s
        sentence = LocRange(start: s.start, end: s.end)
        rate = s.rate
        if let e = s.error.map({ String(cString: $0) }), e != said {
            said = e
            fputs("reading aloud stopped: \(e)\n", stderr)
        }
        if phase == .preparing, let room = VoiceRoom.shared.rate(of: self) {
            if room < 0 { phase = .broken } else if room > 0, !s.waiting { phase = .ready }
        }
    }

    /// Play or pause; the download or the loading again after it failed.
    func toggle() {
        if phase == .failed || phase == .broken { return start() }
        playing ? pause() : play()
    }

    func play() {
        guard let reader, phase == .ready else { return }
        forzac_reader_play(reader)
        MediaKeys.take(self)
        VoiceRoom.shared.changed()
    }

    func pause() {
        guard let reader, playing else { return }
        forzac_reader_pause(reader)
        VoiceRoom.shared.changed()
    }

    func skip(_ forward: Bool) {
        guard let reader, phase == .ready, forzac_reader_skip(reader, forward) else { return }
        read()
        onSentence?()
        VoiceRoom.shared.changed()
    }

    /// The speed `by` presets from this one, 0 the next one round and round; from the next sentence on.
    func changeRate(_ by: Int32) {
        guard let reader, phase == .ready else { return }
        forzac_reader_set_rate(reader, forzac_next_rate(rate, by))
        VoiceRoom.shared.changed()
    }

    func nextTimer() {
        guard let reader, phase == .ready else { return }
        forzac_reader_set_timer(reader, forzac_next_timer(timer.set))
        VoiceRoom.shared.changed()
    }

    // What the media controls show.
    var title = "", authors = "", chapter = "", cover: NSImage?
}

extension VoiceRoom {
    /// The voice's samples a second as `forzac_speaker_rate` gives them; nil when `reader` has no voice here.
    fileprivate func rate(of reader: ReadAloud) -> Int32? { readers.contains(reader) ? speaker.map { forzac_speaker_rate($0) } : nil }
}

/// The system's media controls (Control Centre, the media keys, AirPods): the book read last has them until its player
/// closes.
private enum MediaKeys {
    private static weak var reader: ReadAloud?
    private static var targets: [(MPRemoteCommand, Any)] = []

    static func take(_ r: ReadAloud) {
        reader = r
        if targets.isEmpty {
            let c = MPRemoteCommandCenter.shared()
            let acts: [(MPRemoteCommand, (ReadAloud) -> Void)] = [
                (c.playCommand, { $0.play() }), (c.pauseCommand, { $0.pause() }), (c.togglePlayPauseCommand, { $0.toggle() }),
                (c.nextTrackCommand, { $0.skip(true) }), (c.previousTrackCommand, { $0.skip(false) }),
            ]
            targets = acts.map { command, act in
                (command, command.addTarget { _ in
                    guard let reader else { return .noSuchContent }
                    act(reader)
                    return .success
                })
            }
        }
        update(r)
    }

    static func update(_ r: ReadAloud) {
        guard reader === r else { return }
        var info: [String: Any] = [
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue, MPMediaItemPropertyTitle: r.title,
            MPMediaItemPropertyArtist: r.authors, MPMediaItemPropertyAlbumTitle: r.chapter, MPNowPlayingInfoPropertyPlaybackRate: r.playing ? 1.0 : 0.0,
        ]
        if let cover = r.cover { info[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: cover.size) { _ in cover } }
        let center = MPNowPlayingInfoCenter.default()
        center.nowPlayingInfo = info
        center.playbackState = r.playing ? .playing : .paused
    }

    static func drop(_ r: ReadAloud) {
        guard reader === r else { return }
        reader = nil
        for (command, target) in targets { command.removeTarget(target) }
        targets = []
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        MPNowPlayingInfoCenter.default().playbackState = .stopped
    }
}
