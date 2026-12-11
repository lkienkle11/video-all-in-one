"""What counts as the user's answer. The script cannot know whether a quote was really said; it can refuse the
sentences that are no answer, and one sentence stretched over several questions. Standard library only."""
import re

from machine import Refused

# the user hands the choice back: that is a request for help, not a choice
PUNT = (r"gì cũng được|sao cũng được|t[ùu]y\b|(mày|bạn|em|anh|chị|mi)\s+(cứ\s+)?(tự\s+)?(chọn|quyết)|"
        r"(chọn|quyết)\s+(giùm|hộ|giúp)|(không|ko|chả|chẳng)\s+biết|up to you|you\s+(choose|decide|pick)|whatever|"
        r"don'?t\s+care|no idea|not sure")
NO_REVIEW = (r"(không|ko|khỏi|chẳng|đừng|bỏ)\s+(\w+\s+){0,2}(review|kiểm|soát)|"
             r"(no|without|skip|drop)\s+(the\s+|any\s+)?review")
STOP = r"dừng|ngừng|thôi|bỏ|hu[ỷy]|hủy|stop|cancel|abort|quit"
RESET = r"set ?up|reset|start over|c[àa]i (đặt )?lại|thiết lập lại|làm lại từ đầu"
SHORT = 3          # words: "ok" or "ừ giao đi" may be said twice


def words(quote):
    return re.sub(r"[^\w\s']", " ", quote.lower()).split()


def check(quote, choice, question, used):
    """used: [[normalized quote, question id]] of this topic."""
    said = " ".join(words(quote))
    if re.search(PUNT, quote.lower()):
        raise Refused("that is not a choice: the user handed it back. Explain in plain words what each option means, "
                      "say what you would take if that is allowed here, and ask again. Never answer for them.")
    if question == "user stop" and not re.search(STOP, quote.lower()):
        raise Refused("these words do not say stop. Edit no file. Ask: shall I stop the skill and fix it myself?")
    if question == "user setup" and not re.search(RESET, quote.lower()):
        raise Refused("setting up again forgets the tested models: these words do not ask for it. Ask the user")
    if choice == "self-no-review" and not re.search(NO_REVIEW, quote.lower()):
        raise Refused("dropping the review needs the user's words saying so ('no review', 'không cần review'): ask")
    if len(words(quote)) > SHORT and any(q == said and other != question for q, other in used):
        raise Refused("this sentence already answered another question: ask this one and wait for the answer")
    return said
