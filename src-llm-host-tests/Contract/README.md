# The helper's command line, as DanyWhere uses it

Each file holds the arguments DanyWhere starts `danywhere-llm-host` with for one of its four uses, one argument per line, built
from the fixed test values of DanyWhere's own tests (the paths are made up). None of them holds a key or a port the app chose:
serving takes port 0 and names the port it took on standard output, and reads its key as the first line of standard input
(`../StandardInputTests.cs`, `../ReadinessTests.cs`).

| File                 | DanyWhere builds it in                                                    | Checked by                                         |
| -------------------- | ------------------------------------------------------------------------- | -------------------------------------------------- |
| `serve.args.txt`     | `server::arguments` (`src-tauri/src/local_llm/server.rs`)                 | `the_server_s_arguments_are_the_helper_s_contract` |
| `prepare.args.txt`   | `prepare::arguments` (`src-tauri/src/local_llm/prepare.rs`)               | `the_preparation_s_arguments_are_the_contract`     |
| `plan-fit.args.txt`  | `fit::plan_fit_arguments` (`src-tauri/src/local_llm/fit.rs`)              | `the_plan_s_arguments_are_the_helper_s_contract`   |
| `recommend.args.txt` | `recommend::recommend_arguments` (`src-tauri/src/local_llm/recommend.rs`) | `the_recommendation_s_arguments_are_the_contract`  |

The Rust tests named there check that DanyWhere builds exactly these arguments; `../ContractTests.cs` checks that the helper
accepts them and reads them as DanyWhere means them. A change to the command line on either side turns one of the two red until
the file and the other side follow.
