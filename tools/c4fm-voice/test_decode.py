import importlib.util
from pathlib import Path
import tempfile
import unittest
import wave

spec = importlib.util.spec_from_file_location("voice_decode", Path(__file__).with_name("decode.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def record(end=2400, unit=0, padding=True):
    return dict(protocol="c4fm-vd2", crc_valid_fich=True, frame_end_sample=end,
                unit=unit, bits="0" * 49, corrected=0, padding_ok=padding)


class FakeCodec:
    def __init__(self, value=100.0):
        self.resets = 0
        self.value = value

    def reset(self):
        self.resets += 1

    def decode(self, bits):
        return [self.value] * 160, 0


class VoiceTests(unittest.TestCase):
    def test_rejects_invalid_or_unvalidated_payloads(self):
        for key, value in (("bits", "0" * 48), ("bits", "x" * 49), ("unit", True),
                           ("unit", 5), ("frame_end_sample", -1), ("corrected", 28),
                           ("padding_ok", 1), ("crc_valid_fich", False)):
            item = record()
            item[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                module.validate(item)

    def test_timeline_preserves_missing_units_and_whole_frames(self):
        timeline = module.Timeline()
        self.assertEqual(timeline.missing_samples(2400, 0), 0)
        self.assertEqual(timeline.missing_samples(2400, 2), 160)
        self.assertEqual(timeline.missing_samples(7200, 0), 7 * 160)
        self.assertEqual(timeline.missing_samples(9648, 0), 4 * 160)

    def test_timeline_rejects_reordering_and_excessive_gap(self):
        for end, unit in ((2400, 1), (1200, 2), (3000, 0), (2400 + 31 * 24000, 0)):
            timeline = module.Timeline()
            timeline.missing_samples(2400, 1)
            with self.subTest(end=end, unit=unit), self.assertRaises(ValueError):
                timeline.missing_samples(end, unit)

    def test_arbitrary_burst_gap_preserves_exact_silence(self):
        codec = FakeCodec()
        records = [record(unit=i) for i in range(5)]
        records += [record(end=6048, unit=i) for i in range(5)]
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "voice.wav"
            result = module.render(records, codec, output)
            # 100 ms speech, 52 ms gap, then another 100 ms speech.
            self.assertEqual(result["samples"], 2016)
            self.assertEqual(result["seconds"], 0.252)
            self.assertEqual(result["gap_samples"], 416)
            self.assertEqual(result["partial_gap_samples"], 96)
            self.assertEqual(result["concealed_units"], 2)
            self.assertEqual(codec.resets, 1)
            with wave.open(str(output), "rb") as wav:
                self.assertEqual(wav.getnframes(), 2016)
                pcm = wav.readframes(2016)
            self.assertNotEqual(pcm[:1600], bytes(1600))
            self.assertEqual(pcm[1600:2432], bytes(832))
            self.assertNotEqual(pcm[2432:], bytes(1600))

    def test_timestamp_jitter_does_not_insert_silence(self):
        for end in (4704, 4752, 4800, 4848, 4896):
            timeline = module.Timeline()
            timeline.missing_samples(2400, 4)
            with self.subTest(end=end):
                self.assertEqual(timeline.missing_samples(end, 0), 0)

    def test_eof_pads_only_remaining_units_of_last_frame(self):
        for last in range(5):
            codec = FakeCodec()
            with self.subTest(last=last), tempfile.TemporaryDirectory() as directory:
                output = Path(directory) / "voice.wav"
                result = module.render([record(unit=i) for i in range(last + 1)], codec, output)
                self.assertTrue(result["complete"])
                self.assertEqual(result["samples"], 800)
                self.assertEqual(result["voice_units"], last + 1)
                self.assertEqual(result["concealed_units"], 4 - last)
                self.assertEqual(result["gap_samples"], (4 - last) * 160)
                self.assertEqual(codec.resets, int(last != 4))
                with wave.open(str(output), "rb") as wav:
                    pcm = wav.readframes(800)
                split = (last + 1) * 320
                self.assertNotEqual(pcm[:split], bytes(split))
                self.assertEqual(pcm[split:], bytes((4 - last) * 320))
        timeline = module.Timeline()
        self.assertEqual(timeline.finish_samples(), 0)
        timeline.missing_samples(2400, 2)
        self.assertEqual(timeline.finish_samples(), 320)
        self.assertEqual(timeline.finish_samples(), 0)

    def test_gap_and_bad_padding_are_silence_with_prediction_reset(self):
        codec = FakeCodec()
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "voice.wav"
            result = module.render([record(), record(unit=2, padding=False), record(end=7200)], codec, output)
            self.assertEqual(result["samples"], 15 * 160)
            self.assertEqual(result["concealed_units"], 13)
            self.assertEqual(codec.resets, 4)
            with wave.open(str(output), "rb") as wav:
                self.assertEqual((wav.getframerate(), wav.getnframes()), (8000, 2400))
                pcm = wav.readframes(wav.getnframes())
            self.assertNotEqual(pcm[:320], bytes(320))
            self.assertEqual(pcm[320:10 * 320], bytes(9 * 320))
            self.assertNotEqual(pcm[10 * 320:11 * 320], bytes(320))
            self.assertEqual(pcm[11 * 320:], bytes(4 * 320))

    def test_nonfinite_codec_output_is_suppressed(self):
        codec = FakeCodec(float("nan"))
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "voice.wav"
            result = module.render([record()], codec, output)
            self.assertEqual(result["nonfinite_units"], 1)
            self.assertEqual(codec.resets, 2)
            with wave.open(str(output), "rb") as wav:
                self.assertEqual(wav.readframes(160), bytes(320))

    def test_limiter_and_exclusive_output(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "voice.wav"
            result = module.render([record()], FakeCodec(1e9), output)
            self.assertEqual(result["limited_samples"], 160)
            before = output.read_bytes()
            with self.assertRaises(FileExistsError):
                module.render([record()], FakeCodec(), output)
            self.assertEqual(output.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
