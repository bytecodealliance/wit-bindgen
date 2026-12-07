import Runner

@[export lean_exports_runner_run] def run : Runner.Export.run :=
  Runner.ToTest.manyArguments 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16
