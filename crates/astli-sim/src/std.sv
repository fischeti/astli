// The built-in package, but for `process` and `randomize`. Those who wait for
// the same thing are served in the order they came, by the order they wake in.
package std;

  class semaphore;
    protected int keys;

    function new(int keyCount = 0);
      keys = keyCount;
    endfunction

    function void put(int keyCount = 1);
      keys += keyCount;
    endfunction

    task get(int keyCount = 1);
      wait (keys >= keyCount);
      keys -= keyCount;
    endtask

    function int try_get(int keyCount = 1);
      if (keys < keyCount) return 0;
      keys -= keyCount;
      return 1;
    endfunction
  endclass

  // Without a type it holds messages of any.
  class mailbox #(type T);
    protected T messages[$];
    protected int bound;

    function new(int bound = 0);
      this.bound = bound;
    endfunction

    function int num();
      return messages.size();
    endfunction

    task put(T message);
      wait (bound == 0 || messages.size() < bound);
      messages.push_back(message);
    endtask

    function int try_put(T message);
      if (bound != 0 && messages.size() >= bound) return 0;
      messages.push_back(message);
      return 1;
    endfunction

    task get(inout T message);
      wait (messages.size() > 0);
      message = messages.pop_front();
    endtask

    function int try_get(inout T message);
      if (messages.size() == 0) return 0;
      message = messages.pop_front();
      return 1;
    endfunction

    task peek(inout T message);
      wait (messages.size() > 0);
      message = messages[0];
    endtask

    function int try_peek(inout T message);
      if (messages.size() == 0) return 0;
      message = messages[0];
      return 1;
    endfunction
  endclass

endpackage
