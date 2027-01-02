// Mailboxes and semaphores.
module top;
  typedef struct packed { logic [3:0] id; logic [7:0] data; } item_t;
  class packet;
    int id;
    function new(int id); this.id = id; endfunction
  endclass
  semaphore key = new(1);
  std::semaphore tokens;
  mailbox #(item_t) items = new();
  mailbox #(packet) packets;
  mailbox #(int) narrow = new(2);
  int running, most;

  task automatic guarded(int id);
    key.get();
    running++;
    if (running > most) most = running;
    #3 $display("%0t %0d has the key", $time, id);
    running--;
    key.put();
  endtask

  initial begin
    automatic packet got;
    automatic item_t item;
    automatic int number;
    automatic string text;
    fork guarded(0); guarded(1); guarded(2); join
    $display("most %0d, %0d %0d", most, key.try_get(), key.try_get());
    key.put();

    tokens = new;
    fork
      begin tokens.get(3); $display("%0t three tokens", $time); end
      begin #1 tokens.put(2); #1 tokens.put(); end
    join
    $display("%0d", tokens.try_get());

    fork
      for (int i = 0; i < 4; i++) begin
        items.put('{id: 4'(i), data: 8'(i * 3)});
        #2;
      end
      for (int i = 0; i < 4; i++) begin
        automatic item_t it;
        items.get(it);
        $display("%0t item %0d %0d", $time, it.id, it.data);
      end
    join
    item.data = 8'h77;
    $display("%0d %0d %h", items.num(), items.try_get(item), item.data);

    packets = new();
    for (int i = 0; i < 3; i++) begin automatic packet p = new(i * 10); packets.put(p); end
    packets.peek(got);
    $display("%0d of %0d", got.id, packets.num());
    while (packets.try_get(got)) $display("packet %0d", got.id);

    fork
      for (int i = 0; i < 5; i++) begin narrow.put(i); $display("%0t put %0d", $time, i); end
      repeat (5) begin #5 narrow.get(number); $display("%0t got %0d", $time, number); end
    join
    $display("%0d %0d %0d", narrow.try_put(1), narrow.try_put(2), narrow.try_put(3));
    $finish;
  end
endmodule
