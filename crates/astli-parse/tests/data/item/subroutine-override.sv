// A method says how a subclass may override it, as a constraint does:
// `:initial` or `:extends`, then `:final`, before its lifetime.
class C;
  virtual function :initial int f(); return 1; endfunction
  task :final t(); endtask
  function :initial :final automatic int g(); return 1; endfunction
  pure virtual function :extends void h();
  extern virtual task :initial e();
endclass
class D extends C;
  virtual function :extends int f(); return 2; endfunction
endclass
