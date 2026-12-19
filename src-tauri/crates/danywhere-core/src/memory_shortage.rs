//! DanyWhere: whether what the local post-processing model's helper said
//! (`danywhere-llm-host`, on Sharplight) means that memory was missing, the
//! one place that knows its words. Something holds the memory the model
//! needs (a game, another model, DanyWhere's own speech model where the
//! processor computes, or on a DanyWhere server whatever holds its memory),
//! and the helper can't load the model or can't compute an answer; who it
//! is isn't known, so the notice names nobody: the post-processing is tried once more after a pause
//! (`danywhere_llm::flow`), and the notice names the reason
//! (`post_process_failure::FailureReason::TooLittleMemory`).
//!
//! Each backend says it in words of its own, all of them naming the memory:
//!
//! | who               | what it says                                                                 |
//! |-------------------|------------------------------------------------------------------------------|
//! | the helper's 500  | `{"error":{"message":"Insufficient Memory","type":"server_error",…}}`         |
//! | Metal             | `Insufficient Memory (00000008:kIOGPUCommandBufferCallbackErrorOutOfMemory)` (`MTLCommandBufferError.outOfMemory`) |
//! | Vulkan            | `VulkanException: ErrorOutOfDeviceMemory`, `ErrorOutOfHostMemory` (`VK_ERROR_OUT_OF_DEVICE_MEMORY`, `VK_ERROR_OUT_OF_HOST_MEMORY`), `not enough device memory` |
//! | the CPU (.NET)    | `OutOfMemoryException: Insufficient memory to continue the execution of the program.` |
//! | Sharplight's fit  | `ModelDoesNotFitException: …` (the model doesn't fit the device's free memory) |
//! | the app's start   | `The local model's server ended while it was loading (…): out of memory` (`danywhere_llm::helper`, from the helper's own line) |
//!
//! The words are compared without case, spaces, underscores and other
//! signs, so `out of memory`, `OutOfMemory` and `OUT_OF_MEMORY` are one.
//! "Protected memory" is a crash (`AccessViolationException`), never a
//! want of memory; nor is a missing file or a prompt longer than the
//! context.
//!
//! Only the answer is read here; nothing of it goes to the log.

/// The words, lowercased and without anything but letters and digits.
const SAID: [&str; 6] = [
    "insufficientmemory",
    "outofmemory",
    "outofdevicememory",
    "outofhostmemory",
    "notenoughdevicememory",
    "modeldoesnotfit",
];

/// What a crash says, which names the memory too.
const CRASH: &str = "protectedmemory";

/// The plain words for "not enough memory", which [`SAID`] can't hold
/// without "notenough" matching more than memory.
const NOT_ENOUGH_MEMORY: &str = "notenoughmemory";

/// Whether `said`, an error of the helper or its answer, says that memory
/// was missing (the module's table).
pub fn says_too_little_memory(said: &str) -> bool {
    let plain: String = said
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if plain.contains(CRASH) {
        return false;
    }
    plain.contains(NOT_ENOUGH_MEMORY) || SAID.iter().any(|words| plain.contains(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_backend_s_words_for_missing_memory_are_known() {
        for said in [
            // The helper's answer, as Sharplight's endpoints send it.
            r#"{"error":{"message":"Insufficient Memory","type":"server_error","param":null,"code":null}}"#,
            "Insufficient Memory",
            // Metal's command buffer.
            "Insufficient Memory (00000008:kIOGPUCommandBufferCallbackErrorOutOfMemory)",
            "metal: out of memory",
            // Vulkan.
            "vulkan: VulkanException: ErrorOutOfDeviceMemory",
            "VK_ERROR_OUT_OF_DEVICE_MEMORY",
            "vulkan: VulkanException: ErrorOutOfHostMemory",
            "vulkan: DeviceException: not enough device memory",
            // The CPU: .NET.
            "System.OutOfMemoryException: Insufficient memory to continue the execution of the program.",
            "Not enough memory to load the model",
            // Sharplight's fit check.
            "ModelDoesNotFitException: the model needs 8034 MiB, 2210 MiB are free",
            // The app's own words for a helper that said so and ended.
            "The local model's server ended while it was loading (exit status: 1): out of memory",
        ] {
            assert!(says_too_little_memory(said), "{said}");
        }
    }

    #[test]
    fn other_failures_are_not_missing_memory() {
        for said in [
            // Another 500, and one without a message.
            r#"{"error":{"message":"Object reference not set to an instance of an object.","type":"server_error"}}"#,
            "API request failed with status 500 Internal Server Error: ",
            // A missing file.
            "model file not found: /m/llm/gemma.gguf",
            "Could not find file '/m/llm/gemma.gguf'.",
            "The local model's server ended while it was loading (exit status: 1)",
            // A crash that names the memory.
            "AccessViolationException: Attempted to read or write protected memory.",
            // The prompt longer than the context.
            r#"{"error":{"message":"The prompt does not fit the context","code":"context_length_exceeded"}}"#,
            // Other words with "memory" in them.
            "memory_bytes of 'a' must be a whole number of bytes, at least 0",
            "Memory-mapped file could not be opened",
            "",
        ] {
            assert!(!says_too_little_memory(said), "{said}");
        }
    }
}
