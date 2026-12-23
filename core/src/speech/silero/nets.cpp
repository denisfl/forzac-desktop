// Silero v5_6_ru's three networks on PyTorch Lite 2.1 behind a C ABI (read-aloud, design decision 2): the calls are those
// of the iOS app's SileroNets.mm and the Android app's Silero.kt. Not thread-safe: one call at a time. C++ exceptions
// stop here: a failed call prints its reason and returns null or -1.
#include <ATen/ATen.h>
#include <ATen/Parallel.h>
#include <torch/csrc/jit/mobile/import.h>
#include <torch/csrc/jit/mobile/module.h>
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#ifdef __APPLE__
#include <mach/mach.h>
#endif

using torch::jit::mobile::Module;

struct SileroNets {
  Module tts, accentor, homosolver;
};

static at::Tensor longs(const int64_t *data, std::vector<int64_t> shape) {
  return at::from_blob(const_cast<int64_t *>(data), shape, at::kLong).clone();
}

// A malloc'ed copy of the tensor's floats; the caller gives it to silero_free.
static float *floats(const at::Tensor &t, size_t *len) {
  auto c = t.contiguous();
  *len = c.numel();
  auto out = static_cast<float *>(malloc(*len * sizeof(float)));
  std::copy_n(c.data_ptr<float>(), *len, out);
  return out;
}

static void *failed(const char *what, const std::exception &e) {
  fprintf(stderr, "silero: %s failed: %s\n", what, e.what());
  return nullptr;
}

extern "C" {

SileroNets *silero_load(const char *tts, const char *accentor, const char *homosolver) {
  try {
    return new SileroNets{torch::jit::_load_for_mobile(std::string(tts)), torch::jit::_load_for_mobile(std::string(accentor)),
                          torch::jit::_load_for_mobile(std::string(homosolver))};
  } catch (const std::exception &e) {
    return static_cast<SileroNets *>(failed("loading", e));
  }
}

void silero_unload(SileroNets *nets) { delete nets; }

void silero_free(float *data) { free(data); }

// The sound (24 kHz, -1 to 1) of `n` symbol ids with their sentence types; `rate` divides the sounds' durations.
float *silero_synthesize(SileroNets *nets, const int64_t *ids, const int64_t *types, int64_t n, float rate, size_t *len) {
  try {
    c10::InferenceMode guard;
    std::vector<c10::IValue> in;
    in.emplace_back(longs(ids, {1, n}));
    in.emplace_back(at::full({1}, 4, at::kLong));  // the speaker: xenia
    in.emplace_back(int64_t(24000));
    in.emplace_back();  // pauses by symbol (SSML) are not needed
    in.emplace_back(at::full({1, n}, rate, at::kFloat));
    in.emplace_back(at::ones({1, n}, at::kFloat));
    in.emplace_back();
    in.emplace_back();
    in.emplace_back(std::string("cpu"));
    in.emplace_back(int64_t(-1));
    in.emplace_back(false);
    in.emplace_back(longs(types, {1, n}));
    in.emplace_back(at::zeros({1, n}, at::kLong));
    return floats(nets->tts.forward(in).toTuple()->elements()[0].toTensor(), len);
  } catch (const std::exception &e) {
    return static_cast<float *>(failed("synthesis", e));
  }
}

// The stress network on `n` words: for each word `len / n` logits, the first `*vowels` of the stressed vowel, the rest of
// the "е" said as "ё".
float *silero_stress(SileroNets *nets, const char *const *words, size_t n, size_t *vowels, size_t *len) {
  try {
    c10::InferenceMode guard;
    c10::List<std::string> list;
    for (size_t i = 0; i < n; i++) list.push_back(std::string(words[i]));
    auto out = nets->accentor.forward({c10::IValue(list)}).toTuple();
    at::Tensor stress = out->elements()[0].toTensor(), yo = out->elements()[1].toTensor();
    *vowels = stress.size(1);
    return floats(at::cat({stress, yo}, 1), len);
  } catch (const std::exception &e) {
    return static_cast<float *>(failed("stress", e));
  }
}

// The homograph network on one sentence of `n` ids with the places of [HOMO] and [/HOMO]: above 0 is the second reading.
float *silero_homograph(SileroNets *nets, const int64_t *ids, int64_t n, int64_t start, int64_t end, size_t *len) {
  try {
    c10::InferenceMode guard;
    return floats(nets->homosolver.forward({longs(ids, {1, n}), longs(&start, {1}), longs(&end, {1})}).toTensor(), len);
  } catch (const std::exception &e) {
    return static_cast<float *>(failed("homographs", e));
  }
}

// The threads the networks use, set first when `n` is above 0.
int silero_threads(int n) {
  if (n > 0) at::set_num_threads(n);
  return at::get_num_threads();
}

// The process's memory as Activity Monitor counts it, in bytes; 0 where it is not measured yet.
uint64_t silero_footprint() {
#ifdef __APPLE__
  task_vm_info_data_t info;
  mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
  if (task_info(mach_task_self(), TASK_VM_INFO, reinterpret_cast<task_info_t>(&info), &n) == KERN_SUCCESS)
    return info.phys_footprint;
#endif
  return 0;
}

}  // extern "C"
